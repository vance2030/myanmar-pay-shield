use std::ffi::{CStr, CString};

use myanmar_pay_ffi::ffi::{
    mpay_create_order, mpay_engine_export_snapshot, mpay_engine_free, mpay_engine_new,
    mpay_engine_restore, mpay_free_string, mpay_ingest_notification, mpay_verify_and_apply,
};
use myanmar_pay_ffi::{decode_snapshot, CodecError, PayBridge};

const KBZ_CERT: &str = "1111111111111111111111111111111111111111111111111111111111111111";

#[test]
fn test_crash_restart_persistence_with_burmese_special_chars() {
    let mut b1 = PayBridge::new(10_000, 2);
    // Include pipe '|', newline, quotes, and Burmese UTF-8 to verify lossless hex codec
    let order_json = b1.create_order("မမိုး|Live\n\"Pink_L\"", 25_000, 1800, 10_000, 2, 555);
    assert!(order_json.contains("\"ok\":true"));

    // Extract memo code e.g. #XXXX
    let code_start = order_json.find('#').unwrap();
    let memo_code = &order_json[code_start..code_start + 5];

    let notif_res = b1.ingest_notification(
        "com.kbzbank.kbzpay",
        KBZ_CERT,
        "user_0|slot",
        "KBZPay",
        &format!("You received 25,000.00 Ks from Ko\nMg. Ref: 778899 Note: {}", memo_code),
        10_020,
        10_020,
        2,
    );
    assert!(notif_res.contains("\"status\":\"CREATED\""));

    let verify_res = b1.verify_and_apply(1, None, None, 10_025, 2);
    assert!(verify_res.contains("\"outcome\":\"SETTLED\""));

    // Export snapshot -> Drop b1 -> Restore into b2
    let snapshot = b1.export_snapshot();
    drop(b1);

    let mut b2 = PayBridge::restore(&snapshot).expect("restore must succeed");

    // Replay attack MUST still be blocked after crash-restart!
    let replay = b2.verify_and_apply(1, None, None, 10_030, 2);
    assert!(replay.contains("\"ok\":false"));
    assert!(replay.contains("DuplicateReplay"));

    // Clock rollback below 10_025 MUST still be blocked after restart!
    let rollback = b2.create_order("hacker", 10_000, 600, 9_999, 3, 1);
    assert!(rollback.contains("ClockRollbackDetected"));
}

#[test]
fn test_tampered_or_truncated_snapshot_rejection() {
    let mut b = PayBridge::new(1000, 1);
    b.create_order("buyer1", 50_000, 1800, 1000, 1, 7);
    let snap = b.export_snapshot();

    // 1) Flip 1 char inside body -> checksum mismatch
    let mut tampered = snap.clone();
    let last = tampered.pop().unwrap();
    tampered.push(if last == 'a' { 'b' } else { 'a' });
    assert_eq!(decode_snapshot(&tampered).unwrap_err(), CodecError::ChecksumMismatch);

    // 2) Truncate header
    assert_eq!(decode_snapshot("BAD|123").unwrap_err(), CodecError::InvalidHeader);
}

#[test]
fn test_c_abi_ffi_lifecycle_and_null_safety() {
    unsafe {
        // Null handle must fail gracefully with JSON, never crash
        let null_res = mpay_verify_and_apply(std::ptr::null_mut(), 1, -1, std::ptr::null(), 100, 1);
        let null_str = CStr::from_ptr(null_res).to_str().unwrap().to_owned();
        mpay_free_string(null_res);
        assert!(null_str.contains("NULL_HANDLE"));

        let h = mpay_engine_new(50_000, 1);
        assert!(!h.is_null());

        let thread = CString::new("fb_chat_42").unwrap();
        let o_ptr = mpay_create_order(h, thread.as_ptr(), 40_000, 1800, 50_000, 1, 12);
        let o_json = CStr::from_ptr(o_ptr).to_str().unwrap().to_owned();
        mpay_free_string(o_ptr);
        assert!(o_json.contains("\"ok\":true"));
        let code_idx = o_json.find('#').unwrap();
        let memo = o_json[code_idx..code_idx + 5].to_string();

        let pkg = CString::new("com.kbzbank.kbzpay").unwrap();
        let sig = CString::new(KBZ_CERT).unwrap();
        let slot = CString::new("main").unwrap();
        let title = CString::new("KBZPay").unwrap();
        let body = CString::new(format!(
            "You received 40,000.00 Ks from Daw Mya. Ref: 665544 Note: {}",
            memo
        ))
        .unwrap();

        let n_ptr = mpay_ingest_notification(
            h,
            pkg.as_ptr(),
            sig.as_ptr(),
            slot.as_ptr(),
            title.as_ptr(),
            body.as_ptr(),
            50_010,
            50_010,
            1,
        );
        let n_json = CStr::from_ptr(n_ptr).to_str().unwrap().to_owned();
        mpay_free_string(n_ptr);
        assert!(n_json.contains("\"status\":\"CREATED\""));

        let v_ptr = mpay_verify_and_apply(h, 1, -1, std::ptr::null(), 50_020, 1);
        let v_json = CStr::from_ptr(v_ptr).to_str().unwrap().to_owned();
        mpay_free_string(v_ptr);
        assert!(v_json.contains("\"outcome\":\"SETTLED\""));

        let snap_ptr = mpay_engine_export_snapshot(h);
        let snap_str = CStr::from_ptr(snap_ptr).to_str().unwrap().to_owned();
        mpay_free_string(snap_ptr);
        mpay_engine_free(h);

        let snap_c = CString::new(snap_str).unwrap();
        let mut err_ptr: *mut std::os::raw::c_char = std::ptr::null_mut();
        let h2 = mpay_engine_restore(snap_c.as_ptr(), &mut err_ptr);
        assert!(!h2.is_null());
        assert!(err_ptr.is_null());
        mpay_engine_free(h2);
    }
}
