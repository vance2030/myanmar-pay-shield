use myanmar_pay_core::Direction;

/// Checks for Android 15/16 Sensitive Notification Redaction (Fix #12 / #17).
pub fn is_os_redacted_notification(normalized_text: &str) -> bool {
    let lower = normalized_text.to_ascii_lowercase();
    lower.contains("sensitive notification content hidden")
        || lower.contains("contents hidden")
        || lower.contains("notification content hidden")
}

/// Fix #13: Strict Bilingual (EN + MM) Transaction Direction & Status Classifier.
/// Evaluates Reversal/Pending/Outflow BEFORE Inflow to prevent false positives on phrases
/// like "Transfer received failed" or "Cash out".
pub fn classify_direction(normalized_text: &str) -> Option<Direction> {
    let lower = normalized_text.to_ascii_lowercase();

    const REVERSAL_MARKERS: &[&str] = &[
        "failed",
        "reversed",
        "reversal",
        "refund",
        "cancelled",
        "canceled",
        "unsuccessful",
        "မအောင်မြင်",
        "ပယ်ဖျက်",
        "ပြန်အမ်း",
    ];
    if REVERSAL_MARKERS.iter().any(|m| lower.contains(m)) {
        return Some(Direction::Reversal);
    }

    const PENDING_MARKERS: &[&str] = &[
        "pending",
        "processing",
        "in progress",
        "ဆောင်ရွက်နေ",
        "စောင့်ဆိုင်း",
    ];
    if PENDING_MARKERS.iter().any(|m| lower.contains(m)) {
        return Some(Direction::Pending);
    }

    const OUTFLOW_MARKERS: &[&str] = &[
        "you sent",
        "you transferred",
        "transferred to",
        "sent to",
        "paid to",
        "payment to",
        "cash out",
        "withdrawn",
        "debited",
        "လွှဲပို့ပြီး",
        "ပေးချေပြီး",
        "ငွေထုတ်ယူ",
        "သို့ လွှဲပြီး",
    ];
    if OUTFLOW_MARKERS.iter().any(|m| lower.contains(m)) {
        return Some(Direction::DebitOutflow);
    }

    const INFLOW_MARKERS: &[&str] = &[
        "you received",
        "you have received",
        "received from",
        "credited",
        "cash in",
        "transfer from",
        "received ",
        " received",
        "ရရှိ",
        "လုပ်ဆောင်မှုအောင်မြင်",
        "လက်ခံရရှိ",
        "ငွေလွှဲဝင်",
        "ငွေဝင်",
        "ထံမှ ရရှိ",
    ];
    if INFLOW_MARKERS.iter().any(|m| lower.contains(m)) {
        return Some(Direction::CreditInflow);
    }

    None
}
