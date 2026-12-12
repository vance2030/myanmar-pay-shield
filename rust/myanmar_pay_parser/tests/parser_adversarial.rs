use myanmar_pay_core::{
    Direction, IngestOutcome, Mmk, TrustSource, VerificationEngine, VerifyOutcome, WalletKind,
};
use myanmar_pay_parser::{
    parse_notification, parse_sms, ParseError, RawNotification, RawSms, WalletPolicyRegistry,
};

const KBZ_CERT: &str = "eec9e39171288c4ec71ab0f5d7e24a7babe73c48638aa5bcc094a19082846cfc";
const WAVE_CERT: &str = "2222222222222222222222222222222222222222222222222222222222222222";

#[test]
fn test_fake_notification_cert_and_redaction_rejection() {
    let reg = WalletPolicyRegistry::default_myanmar();

    // Fake app using KBZPay package name with attacker's signing cert
    let fake_cert = RawNotification {
        package_name: "com.kbzbank.kbzpay".into(),
        signer_sha256: "deadbeef".repeat(8),
        account_slot: "user_0".into(),
        title: "KBZPay".into(),
        body: "You received 25,000.00 Ks from Mg Mg. Ref: 998877".into(),
        posted_ts: 1000,
        now_sec: 1000,
        boot_count: 1,
    };
    assert_eq!(
        parse_notification(&fake_cert, &reg).unwrap_err(),
        ParseError::InvalidPackageSignature
    );

    // Unknown third-party app
    let unknown_pkg = RawNotification {
        package_name: "com.fake.notifier".into(),
        signer_sha256: KBZ_CERT.into(),
        ..fake_cert.clone()
    };
    assert_eq!(
        parse_notification(&unknown_pkg, &reg).unwrap_err(),
        ParseError::UntrustedPackage
    );

    // Android 15/16 Sensitive Notification Redaction
    let redacted = RawNotification {
        package_name: "com.kbzbank.kbzpay".into(),
        signer_sha256: KBZ_CERT.into(),
        body: "Sensitive notification content hidden".into(),
        ..fake_cert
    };
    assert_eq!(
        parse_notification(&redacted, &reg).unwrap_err(),
        ParseError::RedactedNotificationContent
    );
}

#[test]
fn test_sms_spoofing_msisdn_rejection_and_legit_sms() {
    let reg = WalletPolicyRegistry::default_myanmar();

    // Attacker sends spoofed SMS from +959 mobile number
    let spoofed = RawSms {
        sender_id: "+959791234567".into(),
        account_slot: "sim_1".into(),
        body: "KBZPay: You received 100,000.00 Ks from Aung Aung. Ref: 556677".into(),
        received_ts: 2000,
        now_sec: 2000,
        boot_count: 1,
    };
    assert_eq!(parse_sms(&spoofed, &reg).unwrap_err(), ParseError::UntrustedSmsSender);

    // Numeric raw phone number without + must also fail
    let spoofed_09 = RawSms {
        sender_id: "09450001112".into(),
        ..spoofed.clone()
    };
    assert_eq!(parse_sms(&spoofed_09, &reg).unwrap_err(), ParseError::UntrustedSmsSender);

    // Legit Alphanumeric Sender ID
    let legit = RawSms {
        sender_id: "KBZPay".into(),
        ..spoofed
    };
    let ev = parse_sms(&legit, &reg).unwrap();
    assert_eq!(ev.source, TrustSource::SmsOnly);
    assert_eq!(ev.wallet, WalletKind::KbzPay);
    assert_eq!(ev.amount, Mmk::new(100_000).unwrap());
    assert_eq!(ev.raw_txn_id.as_deref(), Some("556677"));
}

#[test]
fn test_bilingual_inflow_and_non_inflow_classification() {
    let reg = WalletPolicyRegistry::default_myanmar();

    // WavePay Burmese notification (Zawgyi spelling + Myanmar digits)
    let wave_mm = RawNotification {
        package_name: "mm.com.wavemoney.wavepay".into(),
        signer_sha256: WAVE_CERT.into(),
        account_slot: "user_0".into(),
        title: "WavePay".into(),
        body: "09791112223 ထံမှ ၂၅,၀၀၀ က်ပ္ လက်ခံရရှိပါသည်။ Trans ID: WP998811".into(),
        posted_ts: 3000,
        now_sec: 3000,
        boot_count: 1,
    };
    let ev = parse_notification(&wave_mm, &reg).unwrap();
    assert_eq!(ev.direction, Direction::CreditInflow);
    assert_eq!(ev.amount, Mmk::new(25_000).unwrap());
    assert_eq!(ev.raw_txn_id.as_deref(), Some("WP998811"));
    // WavePay capability exposes_memo_in_push = false -> memo_text must be None
    assert_eq!(ev.memo_text, None);

    // Outflow must NOT classify as CreditInflow
    let outflow = RawNotification {
        body: "You transferred 50,000.00 Ks to Su Su. Ref: 112233".into(),
        ..wave_mm.clone()
    };
    assert_eq!(
        parse_notification(&outflow, &reg).unwrap().direction,
        Direction::DebitOutflow
    );

    // Failed/Reversal must classify as Reversal
    let failed = RawNotification {
        body: "You received 50,000.00 Ks Failed. Ref: 112234".into(),
        ..wave_mm
    };
    assert_eq!(
        parse_notification(&failed, &reg).unwrap().direction,
        Direction::Reversal
    );
}

#[test]
fn test_end_to_end_parser_into_core_express_lane_and_dedup() {
    let reg = WalletPolicyRegistry::default_myanmar();
    let mut eng = VerificationEngine::new(5000, 1);

    let order = eng
        .create_order("live_buyer_99".into(), Mmk::new(35_000).unwrap(), 1800, 5000, 1, 77)
        .unwrap();

    // 1) Official SMS arrives first without Txn ID (amount 35,000 MMK)
    let sms = RawSms {
        sender_id: "KBZPAY".into(),
        account_slot: "main".into(),
        body: "You have received MMK 35,000.00 from Hla Hla.".into(),
        received_ts: 5010,
        now_sec: 5010,
        boot_count: 1,
    };
    let ev_sms = parse_sms(&sms, &reg).unwrap();
    let IngestOutcome::Created { ledger_id } = eng.ingest_event(ev_sms).unwrap() else {
        panic!("expected Created");
    };

    // 2) KBZPay App Notification arrives 20s later with Txn ID + #XXXX Memo Note
    let notif = RawNotification {
        package_name: "com.kbzbank.kbzpay".into(),
        signer_sha256: KBZ_CERT.into(),
        account_slot: "main".into(),
        title: "KBZPay".into(),
        body: format!(
            "You received 35,000.00 Ks from Hla Hla. Ref: 000445566 Note: {}",
            order.memo_code
        ),
        posted_ts: 5030,
        now_sec: 5030,
        boot_count: 1,
    };
    let ev_notif = parse_notification(&notif, &reg).unwrap();
    let merge_res = eng.ingest_event(ev_notif).unwrap();
    assert_eq!(
        merge_res,
        IngestOutcome::MergedDuplicate {
            ledger_id,
            merged_source: TrustSource::NotifAndSms,
        }
    );

    // 3) Lane 1 Express Verification settles the order via extracted Memo Code
    let verified = eng.verify_and_apply(ledger_id, None, None, 5035, 1).unwrap();
    assert_eq!(
        verified,
        VerifyOutcome::Settled {
            order_id: order.id,
            ledger_id,
            via_express_lane: true,
        }
    );
    assert!(eng.verify_audit_chain());
}

#[test]
fn test_kbzpay_parenthesis_slip_ocr() {
    use myanmar_pay_parser::parse_slip_ocr_text;
    let latin_ocr = "+5,000.00 (Ks)\n12/12/2026 10:55:37\n01004363031513763303\nSai Kham Aung (******6707)\n+5,000.00 Ks\n#JT2A";
    let slip = parse_slip_ocr_text(latin_ocr);
    assert!(!slip.is_outflow);
    assert_eq!(slip.amount, Some(Mmk::new(5_000).unwrap()));
    assert_eq!(slip.txn_id.as_deref(), Some("01004363031513763303"));
    assert_eq!(slip.memo_code.unwrap().to_string(), "#JT2A");

    let out_slip = parse_slip_ocr_text("-5,000.00 (Ks)\n01004363031513763303");
    assert!(out_slip.is_outflow);
}
