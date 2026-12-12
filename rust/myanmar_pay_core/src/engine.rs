use std::collections::BTreeMap;

use crate::burmese::extract_memo_code;
use crate::clock::ClockGuard;
use crate::hash::sha256_hex;
use crate::types::*;

const GENESIS_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// Pure Stateful Verification Core (Phase 1).
/// Zero I/O coupling: caller supplies timestamps, entropy, and persists snapshots.
#[derive(Debug, Clone)]
pub struct VerificationEngine {
    clock: ClockGuard,
    next_ledger_id: u64,
    next_order_id: u64,
    ledger: BTreeMap<u64, LedgerEntry>,
    orders: BTreeMap<u64, Order>,
    cooldown_codes: BTreeMap<MemoCode, u64>,
    audit_log: Vec<AuditRecord>,
}

impl VerificationEngine {
    pub fn new(initial_now_sec: u64, initial_boot_count: u64) -> Self {
        Self {
            clock: ClockGuard::new(initial_now_sec, initial_boot_count),
            next_ledger_id: 1,
            next_order_id: 1,
            ledger: BTreeMap::new(),
            orders: BTreeMap::new(),
            cooldown_codes: BTreeMap::new(),
            audit_log: Vec::new(),
        }
    }

    pub fn ledger(&self) -> &BTreeMap<u64, LedgerEntry> {
        &self.ledger
    }

    pub fn orders(&self) -> &BTreeMap<u64, Order> {
        &self.orders
    }

    pub fn audit_log(&self) -> &[AuditRecord] {
        &self.audit_log
    }

    pub fn clock_hwm(&self) -> u64 {
        self.clock.hwm()
    }

    pub fn find_by_canon_txn_id(&self, wallet: Option<WalletKind>, raw_txn_id: &str) -> Option<&LedgerEntry> {
        let cid = Self::canonicalize_txn_id(Some(raw_txn_id))?;
        self.ledger.values().find(|e| {
            wallet.map(|w| w == e.wallet).unwrap_or(true)
                && e.canon_txn_id.as_deref() == Some(cid.as_str())
        })
    }

    /// Verifies cryptographic continuity of the entire local audit log (Fix #16).
    pub fn verify_audit_chain(&self) -> bool {
        let mut expected_prev = GENESIS_HASH.to_string();
        for (idx, rec) in self.audit_log.iter().enumerate() {
            if rec.seq != (idx as u64) + 1 || rec.prev_hash != expected_prev {
                return false;
            }
            let payload = format!("{}|{}|{}|{}", rec.seq, rec.timestamp, rec.action, rec.prev_hash);
            if sha256_hex(payload.as_bytes()) != rec.entry_hash {
                return false;
            }
            expected_prev = rec.entry_hash.clone();
        }
        true
    }

    fn append_audit(&mut self, timestamp: u64, action: String) {
        let seq = (self.audit_log.len() as u64) + 1;
        let prev_hash = self
            .audit_log
            .last()
            .map(|r| r.entry_hash.clone())
            .unwrap_or_else(|| GENESIS_HASH.to_string());
        let payload = format!("{}|{}|{}|{}", seq, timestamp, action, prev_hash);
        let entry_hash = sha256_hex(payload.as_bytes());
        self.audit_log.push(AuditRecord {
            seq,
            timestamp,
            action,
            prev_hash,
            entry_hash,
        });
    }

    fn canonicalize_txn_id(raw: Option<&str>) -> Option<String> {
        let s = raw?.trim().to_ascii_uppercase();
        if s.is_empty() {
            return None;
        }
        let stripped = s.trim_start_matches('0');
        if stripped.is_empty() {
            Some("0".to_string())
        } else {
            Some(stripped.to_string())
        }
    }

    fn generate_unique_memo_code(&self, now_sec: u64, entropy: u64) -> Result<MemoCode, VerifyError> {
        let total_space = 31u32.pow(4);
        let start = (entropy % (total_space as u64)) as u32;
        for step in 0..total_space {
            let idx = (start + step) % total_space;
            let candidate = MemoCode::from_index(idx);
            let in_active_order = self
                .orders
                .values()
                .any(|o| o.memo_code == candidate && matches!(o.status, OrderStatus::Open | OrderStatus::PartialPaid));
            let in_cooldown = self
                .cooldown_codes
                .get(&candidate)
                .map(|&until| now_sec < until)
                .unwrap_or(false);
            if !in_active_order && !in_cooldown {
                return Ok(candidate);
            }
        }
        Err(VerifyError::CodeSpaceExhausted)
    }

    /// Transitions expired open orders and moves their codes into 30-day cooldown.
    pub fn expire_stale_orders(&mut self, now_sec: u64, boot_count: u64) -> Result<usize, VerifyError> {
        self.clock.validate(now_sec, boot_count)?;
        let mut expired_ids = Vec::new();
        for (&oid, order) in &self.orders {
            if matches!(order.status, OrderStatus::Open | OrderStatus::PartialPaid) && now_sec > order.expires_at {
                expired_ids.push((oid, order.memo_code));
            }
        }
        self.clock.commit(now_sec, boot_count)?;
        for (oid, code) in &expired_ids {
            if let Some(o) = self.orders.get_mut(&oid) {
                o.status = OrderStatus::Expired;
            }
            self.cooldown_codes
                .insert(*code, now_sec.saturating_add(CODE_COOLDOWN_SEC));
            self.append_audit(now_sec, format!("ORDER_EXPIRED:{}", oid));
        }
        Ok(expired_ids.len())
    }

    /// Creates an Order with an unambiguous, collision-free `#XXXX` MemoCode.
    pub fn create_order(
        &mut self,
        customer_thread: String,
        total_amount: Mmk,
        ttl_sec: u64,
        now_sec: u64,
        boot_count: u64,
        entropy: u64,
    ) -> Result<Order, VerifyError> {
        // Pre-validate everything before mutating state
        self.clock.validate(now_sec, boot_count)?;
        if ttl_sec == 0 {
            return Err(VerifyError::InvalidTtl);
        }
        let expires_at = now_sec.checked_add(ttl_sec).ok_or(VerifyError::Overflow)?;
        let memo_code = self.generate_unique_memo_code(now_sec, entropy)?;

        // Commit atomically
        self.clock.commit(now_sec, boot_count)?;
        let id = OrderId(self.next_order_id);
        self.next_order_id += 1;

        let order = Order {
            id,
            customer_thread,
            memo_code,
            total_amount,
            paid_amount: Mmk::zero(),
            status: OrderStatus::Open,
            created_at: now_sec,
            expires_at,
            consumed_ledger_ids: Vec::new(),
        };
        self.orders.insert(id.0, order.clone());
        self.append_audit(
            now_sec,
            format!("ORDER_CREATED:{}:{}:{}", id.0, order.memo_code, order.total_amount.get()),
        );
        Ok(order)
    }

    /// Fix #8 & #13: Ingests Notification/SMS with Direction Filter + Two-Tier Exact/Fuzzy Dedup.
    pub fn ingest_event(&mut self, event: IncomingEvent) -> Result<IngestOutcome, VerifyError> {
        self.clock.validate(event.now_sec, event.boot_count)?;

        if event.direction != Direction::CreditInflow {
            self.clock.commit(event.now_sec, event.boot_count)?;
            self.append_audit(
                event.now_sec,
                format!("IGNORED_NON_INFLOW:{:?}:{}", event.direction, event.amount.get()),
            );
            return Ok(IngestOutcome::IgnoredNonInflow {
                direction: event.direction,
            });
        }

        let canon_id = Self::canonicalize_txn_id(event.raw_txn_id.as_deref());

        // Tier-1 Exact Match on Canonical Txn ID
        let mut tier1_match: Option<u64> = None;
        if let Some(ref cid) = canon_id {
            for (&lid, existing) in &self.ledger {
                if existing.wallet == event.wallet
                    && existing.account_slot == event.account_slot
                    && existing.canon_txn_id.as_deref() == Some(cid.as_str())
                {
                    if existing.amount != event.amount {
                        return Err(VerifyError::ConflictingTxnAmount);
                    }
                    tier1_match = Some(lid);
                    break;
                }
            }
        }

        // Tier-2 Fuzzy Match (when SMS omits Txn ID within +/- 120s window)
        let mut tier2_match: Option<u64> = None;
        if tier1_match.is_none() {
            for (&lid, existing) in &self.ledger {
                let id_compatible = existing.canon_txn_id.is_none() || canon_id.is_none();
                let time_diff = existing.event_ts.abs_diff(event.event_ts);
                let sender_compatible = match (&existing.sender_hint, &event.sender_hint) {
                    (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
                    _ => true,
                };
                if id_compatible
                    && existing.wallet == event.wallet
                    && existing.account_slot == event.account_slot
                    && existing.amount == event.amount
                    && time_diff <= DEDUP_TEMPORAL_WINDOW_SEC
                    && sender_compatible
                {
                    tier2_match = Some(lid);
                    break;
                }
            }
        }

        self.clock.commit(event.now_sec, event.boot_count)?;

        if let Some(match_id) = tier1_match.or(tier2_match) {
            let existing = self
                .ledger
                .get_mut(&match_id)
                .ok_or(VerifyError::UnknownLedger(LedgerId(match_id)))?;
            let merged_source = match (existing.source, event.source) {
                (a, b) if a == b => a,
                _ => TrustSource::NotifAndSms,
            };
            existing.source = merged_source;
            if existing.canon_txn_id.is_none() {
                existing.canon_txn_id = canon_id;
            }
            if existing.memo_text.is_none() {
                existing.memo_text = event.memo_text;
            }
            if existing.sender_hint.is_none() {
                existing.sender_hint = event.sender_hint;
            }
            self.append_audit(
                event.now_sec,
                format!("TXN_MERGED_DEDUP:{}:{:?}", match_id, merged_source),
            );
            return Ok(IngestOutcome::MergedDuplicate {
                ledger_id: LedgerId(match_id),
                merged_source,
            });
        }

        let id = LedgerId(self.next_ledger_id);
        self.next_ledger_id += 1;
        let entry = LedgerEntry {
            id,
            wallet: event.wallet,
            account_slot: event.account_slot,
            source: event.source,
            canon_txn_id: canon_id,
            amount: event.amount,
            sender_hint: event.sender_hint,
            memo_text: event.memo_text,
            event_ts: event.event_ts,
            status: TxnStatus::Unclaimed,
        };
        self.ledger.insert(id.0, entry);
        self.append_audit(
            event.now_sec,
            format!("TXN_INGESTED:{}:{}", id.0, event.amount.get()),
        );
        Ok(IngestOutcome::Created { ledger_id: id })
    }

    /// Fix #1, #2, #3, #15, #19: 2-Lane Atomic Verification & Settlement Engine.
    pub fn verify_and_apply(
        &mut self,
        ledger_id: LedgerId,
        scoped_order_id: Option<OrderId>,
        slip_memo_override: Option<&str>,
        now_sec: u64,
        boot_count: u64,
    ) -> Result<VerifyOutcome, VerifyError> {
        // 1. Validate clock & existence BEFORE any mutation
        self.clock.validate(now_sec, boot_count)?;
        let entry = self
            .ledger
            .get(&ledger_id.0)
            .ok_or(VerifyError::UnknownLedger(ledger_id))?
            .clone();

        // 2. Fix #2: Idempotent Consumption / Anti-Replay Check
        if let TxnStatus::Consumed { order_id } = entry.status {
            return Err(VerifyError::DuplicateReplay {
                existing_order_id: order_id,
            });
        }

        // 3. Fix #3: High-value SMS-only requires App Notification or manual confirmation
        if entry.source == TrustSource::SmsOnly && entry.amount.get() > SMS_PROVISIONAL_LIMIT_MMK {
            self.clock.commit(now_sec, boot_count)?;
            self.append_audit(
                now_sec,
                format!("SMS_PROVISIONAL_HOLD:{}:{}", ledger_id.0, entry.amount.get()),
            );
            return Ok(VerifyOutcome::ProvisionalSmsRequiresConfirm {
                ledger_id,
                amount: entry.amount,
            });
        }

        // 4. Determine Lane 1 (#XXXX Express Code) vs Lane 2 (Standard Fallback)
        let memo_source = slip_memo_override.or(entry.memo_text.as_deref());
        let extracted_code = memo_source.and_then(extract_memo_code);

        if let Some(code) = extracted_code {
            // Find matching order by unique memo_code
            let target_opt = self
                .orders
                .values()
                .find(|o| o.memo_code == code)
                .map(|o| o.id);

            if let Some(oid) = target_opt {
                return self.apply_to_order(ledger_id, oid, entry.amount, true, now_sec, boot_count);
            }
            // If code doesn't exist in orders, fall through to UnmatchedPending (never guess!)
            self.clock.commit(now_sec, boot_count)?;
            self.append_audit(now_sec, format!("UNKNOWN_MEMO_CODE:{}:{}", ledger_id.0, code));
            return Ok(VerifyOutcome::UnmatchedPending { ledger_id });
        }

        // Lane 2: Standard Fallback (Order-scoped or Exact Remaining Unambiguous Match)
        if let Some(oid) = scoped_order_id {
            if !self.orders.contains_key(&oid.0) {
                return Err(VerifyError::UnknownOrder(oid));
            }
            return self.apply_to_order(ledger_id, oid, entry.amount, false, now_sec, boot_count);
        }

        // Unscoped Lane 2: only match open, unexpired orders where remaining() == entry.amount
        let candidates: Vec<OrderId> = self
            .orders
            .values()
            .filter(|o| {
                matches!(o.status, OrderStatus::Open | OrderStatus::PartialPaid)
                    && now_sec <= o.expires_at
                    && o.remaining() == entry.amount
            })
            .map(|o| o.id)
            .collect();

        match candidates.len() {
            0 => {
                self.clock.commit(now_sec, boot_count)?;
                Ok(VerifyOutcome::UnmatchedPending { ledger_id })
            }
            1 => self.apply_to_order(ledger_id, candidates[0], entry.amount, false, now_sec, boot_count),
            _ => {
                // Fix #15: Ambiguity Guard (Never auto-pick between colliding customers!)
                self.clock.commit(now_sec, boot_count)?;
                self.append_audit(
                    now_sec,
                    format!("AMBIGUOUS_MATCH:{}:{}candidates", ledger_id.0, candidates.len()),
                );
                Ok(VerifyOutcome::AmbiguousSelectOrder {
                    ledger_id,
                    candidate_order_ids: candidates,
                })
            }
        }
    }

    fn apply_to_order(
        &mut self,
        ledger_id: LedgerId,
        order_id: OrderId,
        amount: Mmk,
        via_express_lane: bool,
        now_sec: u64,
        boot_count: u64,
    ) -> Result<VerifyOutcome, VerifyError> {
        let order = self
            .orders
            .get(&order_id.0)
            .ok_or(VerifyError::UnknownOrder(order_id))?
            .clone();

        if order.status == OrderStatus::Expired || now_sec > order.expires_at || order.status == OrderStatus::Settled {
            self.clock.commit(now_sec, boot_count)?;
            self.append_audit(
                now_sec,
                format!("LATE_OR_CLOSED_PAYMENT:{}:{}", order_id.0, ledger_id.0),
            );
            return Ok(VerifyOutcome::LatePaymentNeedsReview { order_id, ledger_id });
        }

        let new_paid = order.paid_amount.checked_add(amount)?;
        if new_paid > order.total_amount {
            self.clock.commit(now_sec, boot_count)?;
            self.append_audit(
                now_sec,
                format!("OVERPAID_REVIEW:{}:{}:{}", order_id.0, new_paid.get(), order.total_amount.get()),
            );
            return Ok(VerifyOutcome::OverpaidNeedsReview {
                order_id,
                ledger_id,
                paid: new_paid,
                expected: order.total_amount,
            });
        }

        // All preconditions verified -> Atomic State Commit
        self.clock.commit(now_sec, boot_count)?;

        let ledger_mut = self
            .ledger
            .get_mut(&ledger_id.0)
            .ok_or(VerifyError::UnknownLedger(ledger_id))?;
        ledger_mut.status = TxnStatus::Consumed { order_id };

        let order_mut = self
            .orders
            .get_mut(&order_id.0)
            .ok_or(VerifyError::UnknownOrder(order_id))?;
        order_mut.paid_amount = new_paid;
        order_mut.consumed_ledger_ids.push(ledger_id);

        if new_paid == order_mut.total_amount {
            order_mut.status = OrderStatus::Settled;
            self.cooldown_codes.insert(
                order_mut.memo_code,
                now_sec.saturating_add(CODE_COOLDOWN_SEC),
            );
            self.append_audit(
                now_sec,
                format!("ORDER_SETTLED:{}:{}:lane={}", order_id.0, ledger_id.0, via_express_lane),
            );
            Ok(VerifyOutcome::Settled {
                order_id,
                ledger_id,
                via_express_lane,
            })
        } else {
            order_mut.status = OrderStatus::PartialPaid;
            let remaining = order_mut.remaining();
            self.append_audit(
                now_sec,
                format!("ORDER_PARTIAL:{}:{}:rem={}", order_id.0, ledger_id.0, remaining.get()),
            );
            Ok(VerifyOutcome::PartialPaid {
                order_id,
                ledger_id,
                remaining,
                via_express_lane,
            })
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineSnapshot {
    pub clock_hwm: u64,
    pub last_boot_count: u64,
    pub next_ledger_id: u64,
    pub next_order_id: u64,
    pub ledger: Vec<LedgerEntry>,
    pub orders: Vec<Order>,
    pub cooldown_codes: Vec<(MemoCode, u64)>,
    pub audit_log: Vec<AuditRecord>,
}

impl VerificationEngine {
    pub fn export_snapshot(&self) -> EngineSnapshot {
        EngineSnapshot {
            clock_hwm: self.clock.hwm(),
            last_boot_count: self.clock.last_boot_count(),
            next_ledger_id: self.next_ledger_id,
            next_order_id: self.next_order_id,
            ledger: self.ledger.values().cloned().collect(),
            orders: self.orders.values().cloned().collect(),
            cooldown_codes: self.cooldown_codes.iter().map(|(&k, &v)| (k, v)).collect(),
            audit_log: self.audit_log.clone(),
        }
    }

    /// Reconstructs engine only if ALL cryptographic and accounting invariants hold.
    pub fn from_snapshot(snap: EngineSnapshot) -> Result<Self, VerifyError> {
        let mut ledger_map = BTreeMap::new();
        for entry in snap.ledger {
            if entry.id.0 == 0 || entry.id.0 >= snap.next_ledger_id {
                return Err(VerifyError::CorruptedSnapshot("invalid ledger id sequence"));
            }
            if ledger_map.insert(entry.id.0, entry).is_some() {
                return Err(VerifyError::CorruptedSnapshot("duplicate ledger id"));
            }
        }

        let mut orders_map = BTreeMap::new();
        for order in snap.orders {
            if order.id.0 == 0 || order.id.0 >= snap.next_order_id {
                return Err(VerifyError::CorruptedSnapshot("invalid order id sequence"));
            }
            if order.paid_amount > order.total_amount {
                return Err(VerifyError::CorruptedSnapshot("paid exceeds total"));
            }
            let mut sum_consumed: u64 = 0;
            for &lid in &order.consumed_ledger_ids {
                let le = ledger_map
                    .get(&lid.0)
                    .ok_or(VerifyError::CorruptedSnapshot("missing consumed ledger"))?;
                if le.status != (TxnStatus::Consumed { order_id: order.id }) {
                    return Err(VerifyError::CorruptedSnapshot("ledger status mismatch"));
                }
                sum_consumed = sum_consumed
                    .checked_add(le.amount.get())
                    .ok_or(VerifyError::Overflow)?;
            }
            if sum_consumed != order.paid_amount.get() {
                return Err(VerifyError::CorruptedSnapshot("consumed sum mismatch"));
            }
            if order.status == OrderStatus::Settled && order.paid_amount != order.total_amount {
                return Err(VerifyError::CorruptedSnapshot("settled status mismatch"));
            }
            if orders_map.insert(order.id.0, order).is_some() {
                return Err(VerifyError::CorruptedSnapshot("duplicate order id"));
            }
        }

        let mut cooldown_map = BTreeMap::new();
        for (code, until) in snap.cooldown_codes {
            cooldown_map.insert(code, until);
        }

        let eng = Self {
            clock: ClockGuard::from_parts(snap.clock_hwm, snap.last_boot_count),
            next_ledger_id: snap.next_ledger_id,
            next_order_id: snap.next_order_id,
            ledger: ledger_map,
            orders: orders_map,
            cooldown_codes: cooldown_map,
            audit_log: snap.audit_log,
        };

        if !eng.verify_audit_chain() {
            return Err(VerifyError::CorruptedSnapshot("audit hash chain broken"));
        }
        Ok(eng)
    }
}
