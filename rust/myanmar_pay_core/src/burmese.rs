use crate::types::{MemoCode, Mmk, MAX_MMK, SAFE_ALPHABET};

/// Fix #10: Deterministic Zawgyi-to-Unicode Normalizer for Myanmar payment terms & digits.
pub fn normalize_myanmar_text(input: &str) -> String {
    // 1) Normalize common Zawgyi payment words before char-level vowel reordering
    let s = input
        .replace("သိန္း", "သိန်း")
        .replace("ေသာင္း", "သောင်း")
        .replace("ေထာင္", "ထောင်")
        .replace("ခြဲ", "ခွဲ")
        .replace("က်ပ္", "ကျပ်")
        .replace('\u{103A}', "\u{103A}"); // keep asat

    // 2) Convert Myanmar digits '၀'..'၉' to ASCII '0'..'9'
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if ('\u{1040}'..='\u{1049}').contains(&ch) {
            let digit = (ch as u32 - 0x1040) as u8 + b'0';
            out.push(digit as char);
        } else {
            out.push(ch);
        }
    }
    out
}

/// Fix #19: Strict token-boundary extractor for `#XXXX` human-safe reference codes.
/// Avoids false-positive substring matches like "OK74" or "#7K9MX".
pub fn extract_memo_code(input: &str) -> Option<MemoCode> {
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '#' {
            let prev_is_alnum = i > 0 && chars[i - 1].is_ascii_alphanumeric();
            if !prev_is_alnum && i + 4 < chars.len() {
                let after_is_alnum = i + 5 < chars.len() && chars[i + 5].is_ascii_alphanumeric();
                if !after_is_alnum {
                    let mut buf = [0u8; 4];
                    let mut valid = true;
                    for j in 0..4 {
                        let up = chars[i + 1 + j].to_ascii_uppercase();
                        if up.is_ascii() && SAFE_ALPHABET.contains(&(up as u8)) {
                            buf[j] = up as u8;
                        } else {
                            valid = false;
                            break;
                        }
                    }
                    if valid {
                        if let Ok(code) = MemoCode::from_bytes(buf) {
                            return Some(code);
                        }
                    }
                }
            }
        }
        i += 1;
    }
    None
}

/// Exact integer parser for Burmese & English shorthand amounts (zero float arithmetic).
/// Supports: "25,000", "၂၅၀၀၀", "၂ သောင်းခွဲ", "2.5 သိန်း", "15k", "၂သောင်း၅ထောင်"
pub fn parse_burmese_amount(input: &str) -> Option<Mmk> {
    let norm = normalize_myanmar_text(input);
    let cleaned = norm.replace(',', "").replace("ကျပ်", " ").replace("ks", " ").replace("Ks", " ");

    // Parse segmented (number + optional unit + optional 'ခွဲ') phrases cleanly
    let chars: Vec<char> = cleaned.chars().collect();
    let mut idx = 0;
    let mut total: u64 = 0;
    let mut found_any = false;

    while idx < chars.len() {
        if chars[idx].is_ascii_digit() {
            // Read integer part + optional decimal part
            let mut whole: u64 = 0;
            let mut frac_num: u64 = 0;
            let mut frac_scale: u64 = 1;
            let mut seen_dot = false;
            let mut valid_num = true;

            while idx < chars.len() {
                let c = chars[idx];
                if c.is_ascii_digit() {
                    let d = (c as u8 - b'0') as u64;
                    if !seen_dot {
                        whole = whole.checked_mul(10)?.checked_add(d)?;
                    } else if frac_scale < 1_000_000 {
                        frac_num = frac_num.checked_mul(10)?.checked_add(d)?;
                        frac_scale *= 10;
                    } else {
                        valid_num = false;
                        break;
                    }
                    idx += 1;
                } else if c == '.' && !seen_dot {
                    seen_dot = true;
                    idx += 1;
                } else {
                    break;
                }
            }
            if !valid_num {
                return None;
            }

            // Skip spaces before unit
            while idx < chars.len() && chars[idx].is_whitespace() {
                idx += 1;
            }

            let rest: String = chars[idx..].iter().collect();
            let (unit_mult, consumed_chars): (u64, usize) = if rest.starts_with("သိန်း") {
                (100_000, "သိန်း".chars().count())
            } else if rest.starts_with("သောင်း") {
                (10_000, "သောင်း".chars().count())
            } else if rest.starts_with("ထောင်") {
                (1_000, "ထောင်".chars().count())
            } else if rest.starts_with("ရာ") {
                (100, "ရာ".chars().count())
            } else if rest.starts_with('k') || rest.starts_with('K') {
                (1_000, 1)
            } else {
                (1, 0)
            };
            idx += consumed_chars;

            // Exact integer scaling: whole * unit + (frac_num * unit) / frac_scale
            let rem = frac_num.checked_mul(unit_mult)? % frac_scale;
            if rem != 0 {
                return None;
            }
            let part_val = whole
                .checked_mul(unit_mult)?
                .checked_add(frac_num.checked_mul(unit_mult)? / frac_scale)?;

            // Skip spaces before optional "ခွဲ" (half of unit_mult, only valid when unit_mult >= 100)
            while idx < chars.len() && chars[idx].is_whitespace() {
                idx += 1;
            }
            let rest_half: String = chars[idx..].iter().collect();
            let half_add = if unit_mult >= 100 && rest_half.starts_with("ခွဲ") {
                idx += "ခွဲ".chars().count();
                unit_mult / 2
            } else {
                0
            };

            total = total.checked_add(part_val)?.checked_add(half_add)?;
            if total > MAX_MMK {
                return None;
            }
            found_any = true;
        } else {
            idx += 1;
        }
    }

    if found_any {
        Mmk::new(total).ok()
    } else {
        None
    }
}
