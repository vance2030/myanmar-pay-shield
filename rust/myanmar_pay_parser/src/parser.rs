use myanmar_pay_core::burmese::normalize_myanmar_text;
use myanmar_pay_core::{IncomingEvent, Mmk, TrustSource};

use crate::classifier::{classify_direction, is_os_redacted_notification};
use crate::registry::{CertVerifyError, WalletPolicy, WalletPolicyRegistry};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawNotification {
    pub package_name: String,
    pub signer_sha256: String,
    pub account_slot: String,
    pub title: String,
    pub body: String,
    pub posted_ts: u64,
    pub now_sec: u64,
    pub boot_count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawSms {
    pub sender_id: String,
    pub account_slot: String,
    pub body: String,
    pub received_ts: u64,
    pub now_sec: u64,
    pub boot_count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    UntrustedPackage,
    InvalidPackageSignature,
    UntrustedSmsSender,
    RedactedNotificationContent,
    UnrecognizedTemplate,
    MissingAmount,
    InvalidAmountFormat,
}

pub fn parse_notification(
    notif: &RawNotification,
    registry: &WalletPolicyRegistry,
) -> Result<IncomingEvent, ParseError> {
    let policy = registry
        .verify_package_cert(&notif.package_name, &notif.signer_sha256)
        .map_err(|e| match e {
            CertVerifyError::UntrustedPackage => ParseError::UntrustedPackage,
            CertVerifyError::InvalidSignature => ParseError::InvalidPackageSignature,
        })?;

    let combined = format!("{} {}", notif.title, notif.body);
    let norm = normalize_myanmar_text(&combined);

    if is_os_redacted_notification(&norm) {
        return Err(ParseError::RedactedNotificationContent);
    }

    parse_normalized_payload(
        &norm,
        TrustSource::AppNotification,
        policy,
        &notif.account_slot,
        notif.posted_ts,
        notif.now_sec,
        notif.boot_count,
    )
}

pub fn parse_sms(
    sms: &RawSms,
    registry: &WalletPolicyRegistry,
) -> Result<IncomingEvent, ParseError> {
    let policy = registry
        .verify_sms_sender(&sms.sender_id)
        .ok_or(ParseError::UntrustedSmsSender)?;

    let norm = normalize_myanmar_text(&sms.body);

    parse_normalized_payload(
        &norm,
        TrustSource::SmsOnly,
        policy,
        &sms.account_slot,
        sms.received_ts,
        sms.now_sec,
        sms.boot_count,
    )
}

fn parse_normalized_payload(
    norm: &str,
    source: TrustSource,
    policy: &WalletPolicy,
    account_slot: &str,
    event_ts: u64,
    now_sec: u64,
    boot_count: u64,
) -> Result<IncomingEvent, ParseError> {
    let direction = classify_direction(norm).ok_or(ParseError::UnrecognizedTemplate)?;
    let amount = extract_currency_amount_pub(norm)?;
    let raw_txn_id = extract_txn_id_pub(norm);
    let sender_hint = extract_sender_hint(norm);

    let memo_text = if source == TrustSource::AppNotification && !policy.capability.exposes_memo_in_push {
        None
    } else if source == TrustSource::SmsOnly {
        // SMS fallback generally omits memo; extract only if explicitly labeled
        extract_memo_field(norm)
    } else {
        extract_memo_field(norm).or_else(|| Some(norm.to_string()))
    };

    Ok(IncomingEvent {
        source,
        wallet: policy.wallet,
        account_slot: account_slot.to_string(),
        direction,
        raw_txn_id,
        amount,
        sender_hint,
        memo_text,
        event_ts,
        now_sec,
        boot_count,
    })
}

/// Extracts exact integer MMK strictly adjacent to a currency marker (Ks / MMK / Kyat / ကျပ်),
/// preventing phone numbers or Ref IDs from being misread as amounts.
pub fn extract_currency_amount_pub(norm: &str) -> Result<Mmk, ParseError> {
    let lower = norm.to_ascii_lowercase();
    let units = ["mmk", "kyats", "kyat", "ks", "ကျပ်"];

    // 1) Look for "<number> <currency_unit>"
    for unit in units {
        let mut search_from = 0usize;
        while let Some(rel) = lower[search_from..].find(unit) {
            let unit_start = search_from + rel;
            let before = norm[..unit_start].trim_end_matches(|c: char| c.is_whitespace() || c == '(' || c == '[' || c == ':');
            if let Some(num_str) = trailing_number_token(before) {
                return parse_exact_kyat_token(num_str);
            }
            // 2) Also support "<currency_unit> <number>" (e.g., "MMK 25,000")
            let after = norm[unit_start + unit.len()..].trim_start_matches(|c: char| c.is_whitespace() || c == ')' || c == ']' || c == ':');
            if let Some(num_str) = leading_number_token(after) {
                return parse_exact_kyat_token(num_str);
            }
            search_from = unit_start + unit.len();
        }
    }

    Err(ParseError::MissingAmount)
}

fn trailing_number_token(s: &str) -> Option<&str> {
    let mut start = s.len();
    let mut saw_digit = false;
    for (idx, ch) in s.char_indices().rev() {
        if ch.is_ascii_digit() {
            saw_digit = true;
            start = idx;
        } else if ch == ',' || ch == '.' {
            start = idx;
        } else {
            break;
        }
    }
    if saw_digit {
        Some(s[start..].trim_matches(|c| c == ',' || c == '.'))
    } else {
        None
    }
}

fn leading_number_token(s: &str) -> Option<&str> {
    let mut end = 0;
    let mut saw_digit = false;
    for (idx, ch) in s.char_indices() {
        if ch.is_ascii_digit() {
            saw_digit = true;
            end = idx + ch.len_utf8();
        } else if ch == ',' || ch == '.' {
            end = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    if saw_digit {
        Some(s[..end].trim_matches(|c| c == ',' || c == '.'))
    } else {
        None
    }
}

fn parse_exact_kyat_token(token: &str) -> Result<Mmk, ParseError> {
    let clean = token.replace(',', "");
    let mut parts = clean.split('.');
    let whole_str = parts.next().ok_or(ParseError::InvalidAmountFormat)?;
    let frac_str = parts.next();
    if parts.next().is_some() || whole_str.is_empty() {
        return Err(ParseError::InvalidAmountFormat);
    }
    if let Some(frac) = frac_str {
        if !frac.bytes().all(|b| b == b'0') {
            return Err(ParseError::InvalidAmountFormat);
        }
    }
    let val: u64 = whole_str
        .parse()
        .map_err(|_| ParseError::InvalidAmountFormat)?;
    Mmk::new(val).map_err(|_| ParseError::InvalidAmountFormat)
}

pub fn extract_txn_id_pub(norm: &str) -> Option<String> {
    let lower = norm.to_ascii_lowercase();
    let markers = [
        "txn id:",
        "txn id",
        "trans id:",
        "trans id",
        "transaction id:",
        "transaction no:",
        "trans. no:",
        "trans no:",
        "ref.",
        "ငွေလွှဲအမှတ်",
        "လုပ်ဆောင်မှုအမှတ်",
        "ref no:",
        "ref:",
        "id:",
        "လုပ်ငန်းစဉ်အမှတ်",
        "အမှတ်စဉ်",
    ];
    for m in markers {
        if let Some(pos) = lower.find(m) {
            let after = norm[pos + m.len()..]
                .trim_start_matches(|c: char| c.is_whitespace() || c == ':' || c == '-');
            let token: String = after
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            if !token.is_empty() {
                return Some(token);
            }
        }
    }
    None
}

fn extract_sender_hint(norm: &str) -> Option<String> {
    let lower = norm.to_ascii_lowercase();
    for m in ["from ", "ထံမှ "] {
        if let Some(pos) = lower.find(m) {
            let after = norm[pos + m.len()..].trim_start();
            let stop_markers = ["(", ".", ",", "\n", "ref", "txn", "id:", "note", "remark", "မှတ်ချက်"];
            let after_lower = after.to_ascii_lowercase();
            let mut end = after.len();
            for sm in stop_markers {
                if let Some(idx) = after_lower.find(sm) {
                    if idx < end {
                        end = idx;
                    }
                }
            }
            let trimmed = after[..end].trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn extract_memo_field(norm: &str) -> Option<String> {
    let lower = norm.to_ascii_lowercase();
    for m in ["note:", "remark:", "memo:", "မှတ်ချက်:", "မှတ်ချက်"] {
        if let Some(pos) = lower.find(m) {
            let after = norm[pos + m.len()..]
                .trim_start_matches(|c: char| c.is_whitespace() || c == ':' || c == '-');
            let val: String = after
                .chars()
                .take_while(|c| *c != '\n' && *c != '|' && *c != ';')
                .collect();
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}
