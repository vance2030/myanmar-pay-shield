use myanmar_pay_core::burmese::{extract_memo_code, parse_burmese_amount};
use myanmar_pay_core::hash::sha256_hex;
use myanmar_pay_core::*;

fn base_event(amount: u64, ts: u64) -> IncomingEvent {
    IncomingEvent {
        source: TrustSource::AppNotification,
        wallet: WalletKind::KbzPay,
        account_slot: "main_0".to_string(),
        direction: Direction::CreditInflow,
        raw_txn_id: Some(format!("TXN{}", ts)),
        amount: Mmk::new(amount).unwrap(),
        sender_hint: Some("Mg Mg".to_string()),
        memo_text: None,
        event_ts: ts,
        now_sec: ts,
        boot_count: 1,
    }
}

#[test]
fn test_sha256_nist_vector() {
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn test_burmese_amount_and_zawgyi_parsing() {
    assert_eq!(parse_burmese_amount("၂ သောင်းခွဲ"), Some(Mmk::new(25_000).unwrap()));
    assert_eq!(parse_burmese_amount("၂ ေသာင္းခြဲ"), Some(Mmk::new(25_000).unwrap()));
    assert_eq!(parse_burmese_amount("2.5 သိန်း"), Some(Mmk::new(250_000).unwrap()));
    assert_eq!(parse_burmese_amount("15k"), Some(Mmk::new(15_000).unwrap()));
    assert_eq!(parse_burmese_amount("၂သောင်း၅ထောင်"), Some(Mmk::new(25_000).unwrap()));
    assert_eq!(parse_burmese_amount("0"), None);
    // Reject sub-kyat precision
    assert_eq!(parse_burmese_amount("0.00001 သောင်း"), None);
}

#[test]
fn test_memo_code_boundary_safety() {
    assert!(extract_memo_code("ပို့လိုက်ပြီ #7K9M ပါ").is_some());
    assert!(extract_memo_code("ပို့လိုက်ပြီ#7K9Mပါ").is_some());
    // Reject partial/invalid tokens
    assert!(extract_memo_code("OK74").is_none());
    assert!(extract_memo_code("A#7K9M").is_none());
    assert!(extract_memo_code("#7K9MX").is_none());
    // Reject ambiguous chars O, 0, I, 1, L
    assert!(extract_memo_code("#0O1L").is_none());
}

#[test]
fn test_two_tier_notif_sms_dedup() {
    let mut eng = VerificationEngine::new(1000, 1);

    // SMS arrives first without Txn ID
    let mut sms = base_event(50_000, 1000);
    sms.source = TrustSource::SmsOnly;
    sms.raw_txn_id = None;
    let r1 = eng.ingest_event(sms).unwrap();
    let lid = match r1 {
        IngestOutcome::Created { ledger_id } => ledger_id,
        _ => panic!("expected created"),
    };

    // App Notification arrives 40s later with padded leading zeros
    let mut notif = base_event(50_000, 1040);
    notif.source = TrustSource::AppNotification;
    notif.raw_txn_id = Some("000884422".to_string());
    let r2 = eng.ingest_event(notif).unwrap();
    assert_eq!(
        r2,
        IngestOutcome::MergedDuplicate {
            ledger_id: lid,
            merged_source: TrustSource::NotifAndSms
        }
    );
    assert_eq!(eng.ledger().len(), 1);
    assert_eq!(eng.ledger().get(&lid.0).unwrap().canon_txn_id.as_deref(), Some("884422"));
    assert!(eng.verify_audit_chain());
}

#[test]
fn test_replay_attack_and_split_payment_express_lane() {
    let mut eng = VerificationEngine::new(2000, 1);
    let o1 = eng
        .create_order("fb_user_1".into(), Mmk::new(100_000).unwrap(), 1800, 2000, 1, 42)
        .unwrap();
    let o2 = eng
        .create_order("fb_user_2".into(), Mmk::new(50_000).unwrap(), 1800, 2001, 1, 99)
        .unwrap();

    // First split transfer 50,000 with o1's memo code
    let mut ev1 = base_event(50_000, 2010);
    ev1.memo_text = Some(format!("order {}", o1.memo_code));
    let IngestOutcome::Created { ledger_id: l1 } = eng.ingest_event(ev1).unwrap() else {
        panic!("expected created");
    };

    let res1 = eng.verify_and_apply(l1, None, None, 2015, 1).unwrap();
    assert_eq!(
        res1,
        VerifyOutcome::PartialPaid {
            order_id: o1.id,
            ledger_id: l1,
            remaining: Mmk::new(50_000).unwrap(),
            via_express_lane: true,
        }
    );

    // Replay attack: attempt to reuse l1 on o2
    let replay_err = eng.verify_and_apply(l1, Some(o2.id), None, 2020, 1).unwrap_err();
    assert_eq!(replay_err, VerifyError::DuplicateReplay { existing_order_id: o1.id });

    // Second split transfer 50,000 completes o1
    let mut ev2 = base_event(50_000, 2030);
    ev2.raw_txn_id = Some("TXN2030".into());
    ev2.memo_text = Some(format!("{}", o1.memo_code));
    let IngestOutcome::Created { ledger_id: l2 } = eng.ingest_event(ev2).unwrap() else {
        panic!("expected created");
    };
    let res2 = eng.verify_and_apply(l2, None, None, 2035, 1).unwrap();
    assert_eq!(
        res2,
        VerifyOutcome::Settled {
            order_id: o1.id,
            ledger_id: l2,
            via_express_lane: true,
        }
    );
    assert!(eng.verify_audit_chain());
}

#[test]
fn test_live_sale_ambiguity_guard_and_non_inflow_filter() {
    let mut eng = VerificationEngine::new(3000, 1);
    let _a = eng.create_order("buyer_a".into(), Mmk::new(25_000).unwrap(), 1800, 3000, 1, 1).unwrap();
    let _b = eng.create_order("buyer_b".into(), Mmk::new(25_000).unwrap(), 1800, 3001, 1, 2).unwrap();

    // Outgoing cash-out must be ignored
    let mut outflow = base_event(25_000, 3005);
    outflow.direction = Direction::DebitOutflow;
    assert_eq!(
        eng.ingest_event(outflow).unwrap(),
        IngestOutcome::IgnoredNonInflow { direction: Direction::DebitOutflow }
    );
    assert_eq!(eng.ledger().len(), 0);

    // Unscoped inflow without memo code matches 2 open orders -> Ambiguity Guard triggers!
    let ev = base_event(25_000, 3010);
    let IngestOutcome::Created { ledger_id } = eng.ingest_event(ev).unwrap() else {
        panic!("expected created");
    };
    let out = eng.verify_and_apply(ledger_id, None, None, 3015, 1).unwrap();
    match out {
        VerifyOutcome::AmbiguousSelectOrder { candidate_order_ids, .. } => {
            assert_eq!(candidate_order_ids.len(), 2);
        }
        other => panic!("expected ambiguous guard, got {:?}", other),
    }
}

#[test]
fn test_clock_rollback_and_expired_order_hijack_protection() {
    let mut eng = VerificationEngine::new(5000, 3);
    let o1 = eng.create_order("u1".into(), Mmk::new(30_000).unwrap(), 60, 5000, 3, 7).unwrap();

    // Clock rollback after reboot must fail before mutating state
    let rollback = eng.create_order("u2".into(), Mmk::new(30_000).unwrap(), 60, 4900, 4, 8);
    assert_eq!(
        rollback.unwrap_err(),
        VerifyError::ClockRollbackDetected { hwm: 5000, observed: 4900 }
    );

    // Expire o1 at ts = 5100
    assert_eq!(eng.expire_stale_orders(5100, 3).unwrap(), 1);

    // Late payment with expired o1's memo code must NOT auto-settle
    let mut late = base_event(30_000, 5200);
    late.boot_count = 3;
    late.memo_text = Some(format!("{}", o1.memo_code));
    let IngestOutcome::Created { ledger_id } = eng.ingest_event(late).unwrap() else {
        panic!("expected created");
    };
    assert_eq!(
        eng.verify_and_apply(ledger_id, None, None, 5205, 3).unwrap(),
        VerifyOutcome::LatePaymentNeedsReview { order_id: o1.id, ledger_id }
    );

    // High-value SMS-only > 200,000 MMK must hold for confirmation
    let mut big_sms = base_event(250_000, 5300);
    big_sms.boot_count = 3;
    big_sms.source = TrustSource::SmsOnly;
    let IngestOutcome::Created { ledger_id: big_lid } = eng.ingest_event(big_sms).unwrap() else {
        panic!("expected created");
    };
    assert_eq!(
        eng.verify_and_apply(big_lid, None, None, 5305, 3).unwrap(),
        VerifyOutcome::ProvisionalSmsRequiresConfirm {
            ledger_id: big_lid,
            amount: Mmk::new(250_000).unwrap(),
        }
    );
    assert!(eng.verify_audit_chain());
}
