use myanmar_pay_core::engine::EngineSnapshot;
use myanmar_pay_core::hash::sha256_hex;
use myanmar_pay_core::{
    AuditRecord, LedgerEntry, LedgerId, MemoCode, Mmk, Order, OrderId, OrderStatus, TrustSource,
    TxnStatus, VerificationEngine, VerifyError, WalletKind,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodecError {
    InvalidHeader,
    ChecksumMismatch,
    MalformedLine,
    CoreInvariant(VerifyError),
}

fn to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0x0f) as usize] as char);
    }
    s
}

fn from_hex(hex: &str) -> Result<Vec<u8>, CodecError> {
    let b = hex.as_bytes();
    if b.len() % 2 != 0 {
        return Err(CodecError::MalformedLine);
    }
    let mut out = Vec::with_capacity(b.len() / 2);
    for pair in b.chunks_exact(2) {
        let hi = hex_val(pair[0])?;
        let lo = hex_val(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

fn hex_val(c: u8) -> Result<u8, CodecError> {
    match c {
        b'0'..=b'9' => Ok(c - b'0'),
        b'a'..=b'f' => Ok(c - b'a' + 10),
        b'A'..=b'F' => Ok(c - b'A' + 10),
        _ => Err(CodecError::MalformedLine),
    }
}

fn str_to_hex(s: &str) -> String {
    to_hex(s.as_bytes())
}

fn hex_to_str(h: &str) -> Result<String, CodecError> {
    let bytes = from_hex(h)?;
    String::from_utf8(bytes).map_err(|_| CodecError::MalformedLine)
}

fn opt_to_hex(o: &Option<String>) -> String {
    match o {
        Some(s) => format!("1:{}", str_to_hex(s)),
        None => "0".to_string(),
    }
}

fn hex_to_opt(s: &str) -> Result<Option<String>, CodecError> {
    if s == "0" {
        return Ok(None);
    }
    if let Some(rest) = s.strip_prefix("1:") {
        Ok(Some(hex_to_str(rest)?))
    } else {
        Err(CodecError::MalformedLine)
    }
}

fn wallet_to_u8(w: WalletKind) -> u8 {
    match w {
        WalletKind::KbzPay => 0,
        WalletKind::WavePay => 1,
        WalletKind::CbPay => 2,
        WalletKind::AyaPay => 3,
        WalletKind::UabPay => 4,
        WalletKind::YomaBank => 5,
    }
}

fn u8_to_wallet(v: u8) -> Result<WalletKind, CodecError> {
    match v {
        0 => Ok(WalletKind::KbzPay),
        1 => Ok(WalletKind::WavePay),
        2 => Ok(WalletKind::CbPay),
        3 => Ok(WalletKind::AyaPay),
        4 => Ok(WalletKind::UabPay),
        5 => Ok(WalletKind::YomaBank),
        _ => Err(CodecError::MalformedLine),
    }
}

fn source_to_u8(s: TrustSource) -> u8 {
    match s {
        TrustSource::SmsOnly => 0,
        TrustSource::AppNotification => 1,
        TrustSource::NotifAndSms => 2,
    }
}

fn u8_to_source(v: u8) -> Result<TrustSource, CodecError> {
    match v {
        0 => Ok(TrustSource::SmsOnly),
        1 => Ok(TrustSource::AppNotification),
        2 => Ok(TrustSource::NotifAndSms),
        _ => Err(CodecError::MalformedLine),
    }
}

fn order_status_to_u8(s: OrderStatus) -> u8 {
    match s {
        OrderStatus::Open => 0,
        OrderStatus::PartialPaid => 1,
        OrderStatus::Settled => 2,
        OrderStatus::Expired => 3,
    }
}

fn u8_to_order_status(v: u8) -> Result<OrderStatus, CodecError> {
    match v {
        0 => Ok(OrderStatus::Open),
        1 => Ok(OrderStatus::PartialPaid),
        2 => Ok(OrderStatus::Settled),
        3 => Ok(OrderStatus::Expired),
        _ => Err(CodecError::MalformedLine),
    }
}

pub fn encode_snapshot(engine: &VerificationEngine) -> String {
    let snap = engine.export_snapshot();
    let mut body = String::new();
    body.push_str(&format!(
        "META|{}|{}|{}|{}|{}|{}|{}|{}\n",
        snap.clock_hwm,
        snap.last_boot_count,
        snap.next_ledger_id,
        snap.next_order_id,
        snap.ledger.len(),
        snap.orders.len(),
        snap.cooldown_codes.len(),
        snap.audit_log.len()
    ));

    for l in &snap.ledger {
        let (st, oid) = match l.status {
            TxnStatus::Unclaimed => (0u8, 0u64),
            TxnStatus::Consumed { order_id } => (1u8, order_id.0),
        };
        body.push_str(&format!(
            "L|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}\n",
            l.id.0,
            wallet_to_u8(l.wallet),
            str_to_hex(&l.account_slot),
            source_to_u8(l.source),
            opt_to_hex(&l.canon_txn_id),
            l.amount.get(),
            opt_to_hex(&l.sender_hint),
            opt_to_hex(&l.memo_text),
            l.event_ts,
            st,
            oid
        ));
    }

    for o in &snap.orders {
        let lids: Vec<String> = o.consumed_ledger_ids.iter().map(|id| id.0.to_string()).collect();
        body.push_str(&format!(
            "O|{}|{}|{}|{}|{}|{}|{}|{}|{}\n",
            o.id.0,
            str_to_hex(&o.customer_thread),
            str_to_hex(o.memo_code.as_str()),
            o.total_amount.get(),
            o.paid_amount.get(),
            order_status_to_u8(o.status),
            o.created_at,
            o.expires_at,
            lids.join(",")
        ));
    }

    for (code, until) in &snap.cooldown_codes {
        body.push_str(&format!("C|{}|{}\n", str_to_hex(code.as_str()), until));
    }

    for a in &snap.audit_log {
        body.push_str(&format!(
            "A|{}|{}|{}|{}|{}\n",
            a.seq,
            a.timestamp,
            str_to_hex(&a.action),
            a.prev_hash,
            a.entry_hash
        ));
    }

    let mac = sha256_hex(body.as_bytes());
    format!("MYPAY1|{}\n{}", mac, body)
}

pub fn decode_snapshot(encoded: &str) -> Result<VerificationEngine, CodecError> {
    let (header, body) = encoded.split_once('\n').ok_or(CodecError::InvalidHeader)?;
    let expected_mac = header.strip_prefix("MYPAY1|").ok_or(CodecError::InvalidHeader)?;
    if expected_mac.len() != 64 || sha256_hex(body.as_bytes()) != expected_mac {
        return Err(CodecError::ChecksumMismatch);
    }

    let mut lines = body.lines();
    let meta_line = lines.next().ok_or(CodecError::MalformedLine)?;
    let m: Vec<&str> = meta_line.split('|').collect();
    if m.len() != 9 || m[0] != "META" {
        return Err(CodecError::MalformedLine);
    }
    let clock_hwm: u64 = m[1].parse().map_err(|_| CodecError::MalformedLine)?;
    let last_boot_count: u64 = m[2].parse().map_err(|_| CodecError::MalformedLine)?;
    let next_ledger_id: u64 = m[3].parse().map_err(|_| CodecError::MalformedLine)?;
    let next_order_id: u64 = m[4].parse().map_err(|_| CodecError::MalformedLine)?;
    let l_cnt: usize = m[5].parse().map_err(|_| CodecError::MalformedLine)?;
    let o_cnt: usize = m[6].parse().map_err(|_| CodecError::MalformedLine)?;
    let c_cnt: usize = m[7].parse().map_err(|_| CodecError::MalformedLine)?;
    let a_cnt: usize = m[8].parse().map_err(|_| CodecError::MalformedLine)?;

    let mut ledger = Vec::with_capacity(l_cnt);
    for _ in 0..l_cnt {
        let p: Vec<&str> = lines.next().ok_or(CodecError::MalformedLine)?.split('|').collect();
        if p.len() != 12 || p[0] != "L" {
            return Err(CodecError::MalformedLine);
        }
        let id = LedgerId(p[1].parse().map_err(|_| CodecError::MalformedLine)?);
        let wallet = u8_to_wallet(p[2].parse().map_err(|_| CodecError::MalformedLine)?)?;
        let account_slot = hex_to_str(p[3])?;
        let source = u8_to_source(p[4].parse().map_err(|_| CodecError::MalformedLine)?)?;
        let canon_txn_id = hex_to_opt(p[5])?;
        let amt_u64: u64 = p[6].parse().map_err(|_| CodecError::MalformedLine)?;
        let amount = Mmk::new(amt_u64).map_err(CodecError::CoreInvariant)?;
        let sender_hint = hex_to_opt(p[7])?;
        let memo_text = hex_to_opt(p[8])?;
        let event_ts: u64 = p[9].parse().map_err(|_| CodecError::MalformedLine)?;
        let status = match p[10] {
            "0" => TxnStatus::Unclaimed,
            "1" => TxnStatus::Consumed {
                order_id: OrderId(p[11].parse().map_err(|_| CodecError::MalformedLine)?),
            },
            _ => return Err(CodecError::MalformedLine),
        };
        ledger.push(LedgerEntry {
            id,
            wallet,
            account_slot,
            source,
            canon_txn_id,
            amount,
            sender_hint,
            memo_text,
            event_ts,
            status,
        });
    }

    let mut orders = Vec::with_capacity(o_cnt);
    for _ in 0..o_cnt {
        let p: Vec<&str> = lines.next().ok_or(CodecError::MalformedLine)?.split('|').collect();
        if p.len() != 10 || p[0] != "O" {
            return Err(CodecError::MalformedLine);
        }
        let id = OrderId(p[1].parse().map_err(|_| CodecError::MalformedLine)?);
        let customer_thread = hex_to_str(p[2])?;
        let code_str = hex_to_str(p[3])?;
        let code_bytes: [u8; 4] = code_str
            .as_bytes()
            .try_into()
            .map_err(|_| CodecError::MalformedLine)?;
        let memo_code = MemoCode::from_bytes(code_bytes).map_err(CodecError::CoreInvariant)?;
        let total_amount =
            Mmk::new(p[4].parse().map_err(|_| CodecError::MalformedLine)?).map_err(CodecError::CoreInvariant)?;
        let paid_u64: u64 = p[5].parse().map_err(|_| CodecError::MalformedLine)?;
        let paid_amount = if paid_u64 == 0 {
            Mmk::zero()
        } else {
            Mmk::new(paid_u64).map_err(CodecError::CoreInvariant)?
        };
        let status = u8_to_order_status(p[6].parse().map_err(|_| CodecError::MalformedLine)?)?;
        let created_at: u64 = p[7].parse().map_err(|_| CodecError::MalformedLine)?;
        let expires_at: u64 = p[8].parse().map_err(|_| CodecError::MalformedLine)?;
        let mut consumed_ledger_ids = Vec::new();
        if !p[9].is_empty() {
            for item in p[9].split(',') {
                consumed_ledger_ids.push(LedgerId(item.parse().map_err(|_| CodecError::MalformedLine)?));
            }
        }
        orders.push(Order {
            id,
            customer_thread,
            memo_code,
            total_amount,
            paid_amount,
            status,
            created_at,
            expires_at,
            consumed_ledger_ids,
        });
    }

    let mut cooldown_codes = Vec::with_capacity(c_cnt);
    for _ in 0..c_cnt {
        let p: Vec<&str> = lines.next().ok_or(CodecError::MalformedLine)?.split('|').collect();
        if p.len() != 3 || p[0] != "C" {
            return Err(CodecError::MalformedLine);
        }
        let code_str = hex_to_str(p[1])?;
        let code_bytes: [u8; 4] = code_str
            .as_bytes()
            .try_into()
            .map_err(|_| CodecError::MalformedLine)?;
        let code = MemoCode::from_bytes(code_bytes).map_err(CodecError::CoreInvariant)?;
        let until: u64 = p[2].parse().map_err(|_| CodecError::MalformedLine)?;
        cooldown_codes.push((code, until));
    }

    let mut audit_log = Vec::with_capacity(a_cnt);
    for _ in 0..a_cnt {
        let p: Vec<&str> = lines.next().ok_or(CodecError::MalformedLine)?.split('|').collect();
        if p.len() != 6 || p[0] != "A" {
            return Err(CodecError::MalformedLine);
        }
        audit_log.push(AuditRecord {
            seq: p[1].parse().map_err(|_| CodecError::MalformedLine)?,
            timestamp: p[2].parse().map_err(|_| CodecError::MalformedLine)?,
            action: hex_to_str(p[3])?,
            prev_hash: p[4].to_string(),
            entry_hash: p[5].to_string(),
        });
    }

    if lines.next().is_some() {
        return Err(CodecError::MalformedLine);
    }

    VerificationEngine::from_snapshot(EngineSnapshot {
        clock_hwm,
        last_boot_count,
        next_ledger_id,
        next_order_id,
        ledger,
        orders,
        cooldown_codes,
        audit_log,
    })
    .map_err(CodecError::CoreInvariant)
}
