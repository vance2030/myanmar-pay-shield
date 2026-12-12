use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Mutex;

use myanmar_pay_core::{
    IngestOutcome, LedgerId, Mmk, OrderId, VerificationEngine, VerifyOutcome,
};
use myanmar_pay_parser::{
    parse_notification, parse_slip_ocr_text, parse_sms, RawNotification, RawSms,
    WalletPolicyRegistry,
};

use crate::codec::{decode_snapshot, encode_snapshot};
use crate::json::{escape_json, json_err};

pub struct PayBridge {
    engine: VerificationEngine,
    registry: WalletPolicyRegistry,
}

impl PayBridge {
    pub fn new(now_sec: u64, boot_count: u64) -> Self {
        Self {
            engine: VerificationEngine::new(now_sec, boot_count),
            registry: WalletPolicyRegistry::default_myanmar(),
        }
    }

    pub fn restore(encoded_snapshot: &str) -> Result<Self, String> {
        let engine = decode_snapshot(encoded_snapshot).map_err(|e| format!("{:?}", e))?;
        Ok(Self {
            engine,
            registry: WalletPolicyRegistry::default_myanmar(),
        })
    }

    pub fn export_snapshot(&self) -> String {
        encode_snapshot(&self.engine)
    }

    pub fn create_order(
        &mut self,
        customer_thread: &str,
        total_mmk: u64,
        ttl_sec: u64,
        now_sec: u64,
        boot_count: u64,
        entropy: u64,
    ) -> String {
        let amount = match Mmk::new(total_mmk) {
            Ok(a) => a,
            Err(e) => return json_err("INVALID_AMOUNT", &format!("{:?}", e)),
        };
        match self.engine.create_order(
            customer_thread.to_string(),
            amount,
            ttl_sec,
            now_sec,
            boot_count,
            entropy,
        ) {
            Ok(o) => format!(
                "{{\"ok\":true,\"order_id\":{},\"memo_code\":\"{}\",\"total\":{},\"expires_at\":{}}}",
                o.id.0,
                escape_json(&o.memo_code.to_string()),
                o.total_amount.get(),
                o.expires_at
            ),
            Err(e) => json_err("CREATE_ORDER_FAILED", &format!("{:?}", e)),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn ingest_notification(
        &mut self,
        package_name: &str,
        signer_sha256: &str,
        account_slot: &str,
        title: &str,
        body: &str,
        posted_ts: u64,
        now_sec: u64,
        boot_count: u64,
    ) -> String {
        let raw = RawNotification {
            package_name: package_name.to_string(),
            signer_sha256: signer_sha256.to_string(),
            account_slot: account_slot.to_string(),
            title: title.to_string(),
            body: body.to_string(),
            posted_ts,
            now_sec,
            boot_count,
        };
        let event = match parse_notification(&raw, &self.registry) {
            Ok(ev) => ev,
            Err(e) => return json_err("PARSE_NOTIFICATION_REJECTED", &format!("{:?}", e)),
        };
        self.ingest_parsed_event(event)
    }

    pub fn ingest_sms(
        &mut self,
        sender_id: &str,
        account_slot: &str,
        body: &str,
        received_ts: u64,
        now_sec: u64,
        boot_count: u64,
    ) -> String {
        let raw = RawSms {
            sender_id: sender_id.to_string(),
            account_slot: account_slot.to_string(),
            body: body.to_string(),
            received_ts,
            now_sec,
            boot_count,
        };
        let event = match parse_sms(&raw, &self.registry) {
            Ok(ev) => ev,
            Err(e) => return json_err("PARSE_SMS_REJECTED", &format!("{:?}", e)),
        };
        self.ingest_parsed_event(event)
    }

    fn ingest_parsed_event(&mut self, event: myanmar_pay_core::IncomingEvent) -> String {
        match self.engine.ingest_event(event) {
            Ok(IngestOutcome::Created { ledger_id }) => {
                format!("{{\"ok\":true,\"status\":\"CREATED\",\"ledger_id\":{}}}", ledger_id.0)
            }
            Ok(IngestOutcome::MergedDuplicate {
                ledger_id,
                merged_source,
            }) => {
                format!(
                    "{{\"ok\":true,\"status\":\"MERGED_DUPLICATE\",\"ledger_id\":{},\"source\":\"{:?}\"}}",
                    ledger_id.0, merged_source
                )
            }
            Ok(IngestOutcome::IgnoredNonInflow { direction }) => {
                format!(
                    "{{\"ok\":true,\"status\":\"IGNORED_NON_INFLOW\",\"direction\":\"{:?}\"}}",
                    direction
                )
            }
            Err(e) => json_err("INGEST_FAILED", &format!("{:?}", e)),
        }
    }

    pub fn check_slip_ocr(
        &mut self,
        ocr_text: &str,
        slip_memo_override: Option<&str>,
        now_sec: u64,
        boot_count: u64,
    ) -> String {
        let parsed = parse_slip_ocr_text(ocr_text);
        if parsed.is_outflow {
            return "{\"ok\":false,\"status\":\"OUTFLOW_SLIP_REJECTED\"}".to_string();
        }
        let amt_u64 = parsed.amount.map(|a| a.get()).unwrap_or(0);
        let txn_str = parsed.txn_id.as_deref().unwrap_or("");
        let code_str = parsed.memo_code.map(|c| c.to_string()).unwrap_or_default();

        if let Some(ref tid) = parsed.txn_id {
            if let Some(entry) = self.engine.find_by_canon_txn_id(None, tid).cloned() {
                return match entry.status {
                    myanmar_pay_core::TxnStatus::Consumed { order_id } => format!(
                        "{{\"ok\":false,\"status\":\"DUPLICATE_REPLAY\",\"existing_order_id\":{},\"txn_id\":\"{}\",\"amount\":{}}}",
                        order_id.0,
                        escape_json(tid),
                        amt_u64
                    ),
                    myanmar_pay_core::TxnStatus::Unclaimed => {
                        let memo_hint = slip_memo_override.or(if code_str.is_empty() {
                            None
                        } else {
                            Some(code_str.as_str())
                        });
                        self.verify_and_apply(entry.id.0, None, memo_hint, now_sec, boot_count)
                    }
                };
            }
        }

        format!(
            "{{\"ok\":true,\"status\":\"SLIP_UNVERIFIED_NO_LEDGER_MATCH\",\"amount\":{},\"txn_id\":\"{}\",\"memo_code\":\"{}\"}}",
            amt_u64,
            escape_json(txn_str),
            escape_json(&code_str)
        )
    }

    pub fn verify_and_apply(
        &mut self,
        ledger_id: u64,
        scoped_order_id: Option<u64>,
        slip_memo_override: Option<&str>,
        now_sec: u64,
        boot_count: u64,
    ) -> String {
        match self.engine.verify_and_apply(
            LedgerId(ledger_id),
            scoped_order_id.map(OrderId),
            slip_memo_override,
            now_sec,
            boot_count,
        ) {
            Ok(VerifyOutcome::Settled {
                order_id,
                ledger_id,
                via_express_lane,
            }) => format!(
                "{{\"ok\":true,\"outcome\":\"SETTLED\",\"order_id\":{},\"ledger_id\":{},\"express\":{}}}",
                order_id.0, ledger_id.0, via_express_lane
            ),
            Ok(VerifyOutcome::PartialPaid {
                order_id,
                ledger_id,
                remaining,
                via_express_lane,
            }) => format!(
                "{{\"ok\":true,\"outcome\":\"PARTIAL_PAID\",\"order_id\":{},\"ledger_id\":{},\"remaining\":{},\"express\":{}}}",
                order_id.0, ledger_id.0, remaining.get(), via_express_lane
            ),
            Ok(VerifyOutcome::ProvisionalSmsRequiresConfirm { ledger_id, amount }) => format!(
                "{{\"ok\":true,\"outcome\":\"PROVISIONAL_SMS_CONFIRM\",\"ledger_id\":{},\"amount\":{}}}",
                ledger_id.0, amount.get()
            ),
            Ok(VerifyOutcome::LatePaymentNeedsReview { order_id, ledger_id }) => format!(
                "{{\"ok\":true,\"outcome\":\"LATE_PAYMENT_REVIEW\",\"order_id\":{},\"ledger_id\":{}}}",
                order_id.0, ledger_id.0
            ),
            Ok(VerifyOutcome::OverpaidNeedsReview {
                order_id,
                ledger_id,
                paid,
                expected,
            }) => format!(
                "{{\"ok\":true,\"outcome\":\"OVERPAID_REVIEW\",\"order_id\":{},\"ledger_id\":{},\"paid\":{},\"expected\":{}}}",
                order_id.0, ledger_id.0, paid.get(), expected.get()
            ),
            Ok(VerifyOutcome::AmbiguousSelectOrder {
                ledger_id,
                candidate_order_ids,
            }) => {
                let ids: Vec<String> = candidate_order_ids.iter().map(|i| i.0.to_string()).collect();
                format!(
                    "{{\"ok\":true,\"outcome\":\"AMBIGUOUS_SELECT_ORDER\",\"ledger_id\":{},\"candidates\":[{}]}}",
                    ledger_id.0,
                    ids.join(",")
                )
            }
            Ok(VerifyOutcome::UnmatchedPending { ledger_id }) => format!(
                "{{\"ok\":true,\"outcome\":\"UNMATCHED_PENDING\",\"ledger_id\":{}}}",
                ledger_id.0
            ),
            Err(e) => json_err("VERIFY_FAILED", &format!("{:?}", e)),
        }
    }
}

pub struct EngineHandle {
    inner: Mutex<PayBridge>,
}

fn to_c_str(s: String) -> *mut c_char {
    match CString::new(s) {
        Ok(cs) => cs.into_raw(),
        Err(_) => CString::new("{\"ok\":false,\"error\":\"FFI_NUL_BYTE\"}")
            .map(|c| c.into_raw())
            .unwrap_or(std::ptr::null_mut()),
    }
}

unsafe fn read_c_str<'a>(ptr: *const c_char) -> Result<&'a str, &'static str> {
    if ptr.is_null() {
        return Err("NULL_POINTER");
    }
    CStr::from_ptr(ptr).to_str().map_err(|_| "INVALID_UTF8")
}

#[no_mangle]
pub extern "C" fn mpay_engine_new(now_sec: u64, boot_count: u64) -> *mut EngineHandle {
    let res = catch_unwind(|| {
        Box::into_raw(Box::new(EngineHandle {
            inner: Mutex::new(PayBridge::new(now_sec, boot_count)),
        }))
    });
    res.unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn mpay_engine_restore(
    snapshot_cstr: *const c_char,
    out_err: *mut *mut c_char,
) -> *mut EngineHandle {
    let res = catch_unwind(AssertUnwindSafe(|| {
        let snap = match read_c_str(snapshot_cstr) {
            Ok(s) => s,
            Err(e) => {
                if !out_err.is_null() {
                    *out_err = to_c_str(json_err("RESTORE_BAD_INPUT", e));
                }
                return std::ptr::null_mut();
            }
        };
        match PayBridge::restore(snap) {
            Ok(bridge) => Box::into_raw(Box::new(EngineHandle {
                inner: Mutex::new(bridge),
            })),
            Err(e) => {
                if !out_err.is_null() {
                    *out_err = to_c_str(json_err("RESTORE_FAILED", &e));
                }
                std::ptr::null_mut()
            }
        }
    }));
    res.unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn mpay_engine_export_snapshot(handle: *const EngineHandle) -> *mut c_char {
    let res = catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return to_c_str(json_err("NULL_HANDLE", "engine handle is null"));
        }
        let guard = match (*handle).inner.lock() {
            Ok(g) => g,
            Err(_) => return to_c_str(json_err("MUTEX_POISONED", "lock failed")),
        };
        to_c_str(guard.export_snapshot())
    }));
    res.unwrap_or_else(|_| to_c_str(json_err("PANIC", "unexpected panic")))
}

#[no_mangle]
pub unsafe extern "C" fn mpay_create_order(
    handle: *mut EngineHandle,
    thread: *const c_char,
    total_mmk: u64,
    ttl_sec: u64,
    now_sec: u64,
    boot_count: u64,
    entropy: u64,
) -> *mut c_char {
    let res = catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return to_c_str(json_err("NULL_HANDLE", "engine handle is null"));
        }
        let t = match read_c_str(thread) {
            Ok(s) => s,
            Err(e) => return to_c_str(json_err("BAD_INPUT", e)),
        };
        let mut guard = match (*handle).inner.lock() {
            Ok(g) => g,
            Err(_) => return to_c_str(json_err("MUTEX_POISONED", "lock failed")),
        };
        to_c_str(guard.create_order(t, total_mmk, ttl_sec, now_sec, boot_count, entropy))
    }));
    res.unwrap_or_else(|_| to_c_str(json_err("PANIC", "unexpected panic")))
}

#[no_mangle]
pub unsafe extern "C" fn mpay_ingest_notification(
    handle: *mut EngineHandle,
    pkg: *const c_char,
    sig: *const c_char,
    slot: *const c_char,
    title: *const c_char,
    body: *const c_char,
    posted_ts: u64,
    now_sec: u64,
    boot_count: u64,
) -> *mut c_char {
    let res = catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return to_c_str(json_err("NULL_HANDLE", "engine handle is null"));
        }
        let (pkg_s, sig_s, slot_s, title_s, body_s) = match (
            read_c_str(pkg),
            read_c_str(sig),
            read_c_str(slot),
            read_c_str(title),
            read_c_str(body),
        ) {
            (Ok(a), Ok(b), Ok(c), Ok(d), Ok(e)) => (a, b, c, d, e),
            _ => return to_c_str(json_err("BAD_INPUT", "null or invalid utf8 argument")),
        };
        let mut guard = match (*handle).inner.lock() {
            Ok(g) => g,
            Err(_) => return to_c_str(json_err("MUTEX_POISONED", "lock failed")),
        };
        to_c_str(guard.ingest_notification(
            pkg_s, sig_s, slot_s, title_s, body_s, posted_ts, now_sec, boot_count,
        ))
    }));
    res.unwrap_or_else(|_| to_c_str(json_err("PANIC", "unexpected panic")))
}

#[no_mangle]
pub unsafe extern "C" fn mpay_ingest_sms(
    handle: *mut EngineHandle,
    sender: *const c_char,
    slot: *const c_char,
    body: *const c_char,
    recv_ts: u64,
    now_sec: u64,
    boot_count: u64,
) -> *mut c_char {
    let res = catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return to_c_str(json_err("NULL_HANDLE", "engine handle is null"));
        }
        let (sender_s, slot_s, body_s) =
            match (read_c_str(sender), read_c_str(slot), read_c_str(body)) {
                (Ok(a), Ok(b), Ok(c)) => (a, b, c),
                _ => return to_c_str(json_err("BAD_INPUT", "null or invalid utf8 argument")),
            };
        let mut guard = match (*handle).inner.lock() {
            Ok(g) => g,
            Err(_) => return to_c_str(json_err("MUTEX_POISONED", "lock failed")),
        };
        to_c_str(guard.ingest_sms(sender_s, slot_s, body_s, recv_ts, now_sec, boot_count))
    }));
    res.unwrap_or_else(|_| to_c_str(json_err("PANIC", "unexpected panic")))
}

#[no_mangle]
pub unsafe extern "C" fn mpay_verify_and_apply(
    handle: *mut EngineHandle,
    ledger_id: u64,
    scoped_order_id: i64,
    slip_memo: *const c_char,
    now_sec: u64,
    boot_count: u64,
) -> *mut c_char {
    let res = catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return to_c_str(json_err("NULL_HANDLE", "engine handle is null"));
        }
        let scoped = if scoped_order_id > 0 {
            Some(scoped_order_id as u64)
        } else {
            None
        };
        let memo_opt = if slip_memo.is_null() {
            None
        } else {
            match read_c_str(slip_memo) {
                Ok(s) if !s.is_empty() => Some(s),
                Ok(_) => None,
                Err(e) => return to_c_str(json_err("BAD_INPUT", e)),
            }
        };
        let mut guard = match (*handle).inner.lock() {
            Ok(g) => g,
            Err(_) => return to_c_str(json_err("MUTEX_POISONED", "lock failed")),
        };
        to_c_str(guard.verify_and_apply(ledger_id, scoped, memo_opt, now_sec, boot_count))
    }));
    res.unwrap_or_else(|_| to_c_str(json_err("PANIC", "unexpected panic")))
}

#[no_mangle]
pub unsafe extern "C" fn mpay_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        let _ = CString::from_raw(ptr);
    }
}

#[no_mangle]
pub unsafe extern "C" fn mpay_engine_free(handle: *mut EngineHandle) {
    if !handle.is_null() {
        let _ = Box::from_raw(handle);
    }
}

#[no_mangle]
pub unsafe extern "C" fn mpay_check_slip_ocr(
    handle: *mut EngineHandle,
    ocr_text: *const c_char,
    slip_memo: *const c_char,
    now_sec: u64,
    boot_count: u64,
) -> *mut c_char {
    let res = catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return to_c_str(json_err("NULL_HANDLE", "engine handle is null"));
        }
        let ocr_s = match read_c_str(ocr_text) {
            Ok(s) => s,
            Err(e) => return to_c_str(json_err("BAD_INPUT", e)),
        };
        let memo_opt = if slip_memo.is_null() {
            None
        } else {
            match read_c_str(slip_memo) {
                Ok(s) if !s.is_empty() => Some(s),
                _ => None,
            }
        };
        let mut guard = match (*handle).inner.lock() {
            Ok(g) => g,
            Err(_) => return to_c_str(json_err("MUTEX_POISONED", "lock failed")),
        };
        to_c_str(guard.check_slip_ocr(ocr_s, memo_opt, now_sec, boot_count))
    }));
    res.unwrap_or_else(|_| to_c_str(json_err("PANIC", "unexpected panic")))
}
