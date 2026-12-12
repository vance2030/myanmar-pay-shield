use std::fmt;

pub const MAX_MMK: u64 = 100_000_000_000;
pub const DEDUP_TEMPORAL_WINDOW_SEC: u64 = 120;
pub const CODE_COOLDOWN_SEC: u64 = 30 * 24 * 3600;
pub const SMS_PROVISIONAL_LIMIT_MMK: u64 = 200_000;

/// 31 unambiguous uppercase chars (excluded: 0, O, 1, I, L) -> 31^4 = 923,521 codes
pub const SAFE_ALPHABET: &[u8; 31] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Mmk(u64);

impl Mmk {
    pub fn new(amount: u64) -> Result<Self, VerifyError> {
        if amount == 0 || amount > MAX_MMK {
            return Err(VerifyError::InvalidAmount);
        }
        Ok(Self(amount))
    }

    pub const fn zero() -> Self {
        Self(0)
    }

    pub const fn get(self) -> u64 {
        self.0
    }

    pub fn checked_add(self, rhs: Self) -> Result<Self, VerifyError> {
        let sum = self.0.checked_add(rhs.0).ok_or(VerifyError::Overflow)?;
        if sum > MAX_MMK {
            return Err(VerifyError::Overflow);
        }
        Ok(Self(sum))
    }

    pub fn saturating_sub(self, rhs: Self) -> Self {
        Self(self.0.saturating_sub(rhs.0))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OrderId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LedgerId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MemoCode([u8; 4]);

impl MemoCode {
    pub fn from_bytes(bytes: [u8; 4]) -> Result<Self, VerifyError> {
        if bytes.iter().all(|b| SAFE_ALPHABET.contains(b)) {
            Ok(Self(bytes))
        } else {
            Err(VerifyError::InvalidMemoCode)
        }
    }

    pub fn from_index(mut idx: u32) -> Self {
        let mut buf = [0u8; 4];
        let base = SAFE_ALPHABET.len() as u32;
        for i in (0..4).rev() {
            buf[i] = SAFE_ALPHABET[(idx % base) as usize];
            idx /= base;
        }
        Self(buf)
    }

    pub fn as_str(&self) -> &str {
        // SAFE_ALPHABET contains pure ASCII bytes; invariant guaranteed by constructors.
        std::str::from_utf8(&self.0).unwrap_or("2222")
    }
}

impl fmt::Display for MemoCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{}", self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WalletKind {
    KbzPay,
    WavePay,
    CbPay,
    AyaPay,
    UabPay,
    YomaBank,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TrustSource {
    SmsOnly,
    AppNotification,
    NotifAndSms,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    CreditInflow,
    DebitOutflow,
    Pending,
    Reversal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderStatus {
    Open,
    PartialPaid,
    Settled,
    Expired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TxnStatus {
    Unclaimed,
    Consumed { order_id: OrderId },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncomingEvent {
    pub source: TrustSource,
    pub wallet: WalletKind,
    pub account_slot: String,
    pub direction: Direction,
    pub raw_txn_id: Option<String>,
    pub amount: Mmk,
    pub sender_hint: Option<String>,
    pub memo_text: Option<String>,
    pub event_ts: u64,
    pub now_sec: u64,
    pub boot_count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerEntry {
    pub id: LedgerId,
    pub wallet: WalletKind,
    pub account_slot: String,
    pub source: TrustSource,
    pub canon_txn_id: Option<String>,
    pub amount: Mmk,
    pub sender_hint: Option<String>,
    pub memo_text: Option<String>,
    pub event_ts: u64,
    pub status: TxnStatus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Order {
    pub id: OrderId,
    pub customer_thread: String,
    pub memo_code: MemoCode,
    pub total_amount: Mmk,
    pub paid_amount: Mmk,
    pub status: OrderStatus,
    pub created_at: u64,
    pub expires_at: u64,
    pub consumed_ledger_ids: Vec<LedgerId>,
}

impl Order {
    pub fn remaining(&self) -> Mmk {
        self.total_amount.saturating_sub(self.paid_amount)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditRecord {
    pub seq: u64,
    pub timestamp: u64,
    pub action: String,
    pub prev_hash: String,
    pub entry_hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IngestOutcome {
    IgnoredNonInflow { direction: Direction },
    Created { ledger_id: LedgerId },
    MergedDuplicate { ledger_id: LedgerId, merged_source: TrustSource },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyOutcome {
    Settled {
        order_id: OrderId,
        ledger_id: LedgerId,
        via_express_lane: bool,
    },
    PartialPaid {
        order_id: OrderId,
        ledger_id: LedgerId,
        remaining: Mmk,
        via_express_lane: bool,
    },
    ProvisionalSmsRequiresConfirm {
        ledger_id: LedgerId,
        amount: Mmk,
    },
    LatePaymentNeedsReview {
        order_id: OrderId,
        ledger_id: LedgerId,
    },
    OverpaidNeedsReview {
        order_id: OrderId,
        ledger_id: LedgerId,
        paid: Mmk,
        expected: Mmk,
    },
    AmbiguousSelectOrder {
        ledger_id: LedgerId,
        candidate_order_ids: Vec<OrderId>,
    },
    UnmatchedPending {
        ledger_id: LedgerId,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyError {
    InvalidAmount,
    Overflow,
    InvalidTtl,
    ClockRollbackDetected { hwm: u64, observed: u64 },
    UnknownLedger(LedgerId),
    UnknownOrder(OrderId),
    DuplicateReplay { existing_order_id: OrderId },
    ConflictingTxnAmount,
    CodeSpaceExhausted,
    InvalidMemoCode,
    CorruptedSnapshot(&'static str),
}
