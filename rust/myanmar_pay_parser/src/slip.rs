use myanmar_pay_core::burmese::{extract_memo_code, normalize_myanmar_text};
use myanmar_pay_core::{Direction, MemoCode, Mmk};

use crate::classifier::classify_direction;
use crate::parser::{extract_currency_amount_pub, extract_txn_id_pub};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlipOcrParsed {
    pub is_outflow: bool,
    pub amount: Option<Mmk>,
    pub txn_id: Option<String>,
    pub memo_code: Option<MemoCode>,
}

/// Detects standalone 14-to-24 digit bank transaction IDs (e.g. KBZPay 01004363031513763303)
/// even when Burmese labels next to them are unread by Latin OCR.
pub fn extract_standalone_long_txn_id(norm: &str) -> Option<String> {
    for tok in norm.split(|c: char| !c.is_ascii_alphanumeric()) {
        if tok.len() >= 14 && tok.len() <= 24 && tok.bytes().all(|b| b.is_ascii_digit()) {
            return Some(tok.to_string());
        }
    }
    None
}

fn has_signed_amount_prefix(norm: &str, sign: char) -> bool {
    let chars: Vec<char> = norm.chars().collect();
    for i in 0..chars.len() {
        if chars[i] == sign {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if j < chars.len() && chars[j].is_ascii_digit() {
                return true;
            }
        }
    }
    false
}

pub fn parse_slip_ocr_text(raw_ocr: &str) -> SlipOcrParsed {
    let norm = normalize_myanmar_text(raw_ocr);
    let dir = classify_direction(&norm);
    let is_outflow = has_signed_amount_prefix(&norm, '-')
        || matches!(dir, Some(Direction::DebitOutflow | Direction::Reversal));
    let amount = extract_currency_amount_pub(&norm).ok();
    let txn_id = extract_txn_id_pub(&norm).or_else(|| extract_standalone_long_txn_id(&norm));
    let memo_code = extract_memo_code(&norm);
    SlipOcrParsed {
        is_outflow,
        amount,
        txn_id,
        memo_code,
    }
}
