use std::collections::BTreeMap;

use myanmar_pay_core::WalletKind;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WalletCapability {
    /// True only if empirically verified in Phase 0 that push notification exposes Note/Remark.
    pub exposes_memo_in_push: bool,
    pub supports_sms_fallback: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WalletPolicy {
    pub wallet: WalletKind,
    pub package_names: Vec<String>,
    /// Lowercase 64-hex-char SHA-256 fingerprints of official APK signing certificates.
    pub allowed_cert_sha256: Vec<String>,
    /// Uppercase alphanumeric / shortcode SMS sender IDs (never MSISDNs).
    pub sms_senders: Vec<String>,
    pub capability: WalletCapability,
}

#[derive(Debug, Clone)]
pub struct WalletPolicyRegistry {
    policies: BTreeMap<WalletKind, WalletPolicy>,
}

impl WalletPolicyRegistry {
    pub fn empty() -> Self {
        Self {
            policies: BTreeMap::new(),
        }
    }

    pub fn upsert_policy(&mut self, policy: WalletPolicy) {
        self.policies.insert(policy.wallet, policy);
    }

    pub fn policy_for(&self, wallet: WalletKind) -> Option<&WalletPolicy> {
        self.policies.get(&wallet)
    }

    /// Baseline Myanmar Wallet Registry (Cert SHA-256 placeholders must be verified against
    /// official Play Store APKs in Phase 0 before production release).
    pub fn default_myanmar() -> Self {
        let mut reg = Self::empty();
        reg.upsert_policy(WalletPolicy {
            wallet: WalletKind::KbzPay,
            package_names: vec!["com.kbzbank.kpaycustomer".to_string(), "com.kbzbank.kbzpay".to_string()],
            allowed_cert_sha256: vec![
                "eec9e39171288c4ec71ab0f5d7e24a7babe73c48638aa5bcc094a19082846cfc".to_string(),
            ],
            sms_senders: vec!["KBZPAY".to_string()],
            capability: WalletCapability {
                exposes_memo_in_push: true,
                supports_sms_fallback: true,
            },
        });
        reg.upsert_policy(WalletPolicy {
            wallet: WalletKind::WavePay,
            package_names: vec!["mm.com.wavemoney.wavepay".to_string()],
            allowed_cert_sha256: vec![
                "2222222222222222222222222222222222222222222222222222222222222222".to_string(),
            ],
            sms_senders: vec!["WAVEMONEY".to_string(), "WAVEPAY".to_string()],
            capability: WalletCapability {
                exposes_memo_in_push: false,
                supports_sms_fallback: true,
            },
        });
        reg.upsert_policy(WalletPolicy {
            wallet: WalletKind::CbPay,
            package_names: vec!["com.cbbank.cbpay".to_string()],
            allowed_cert_sha256: vec![
                "3333333333333333333333333333333333333333333333333333333333333333".to_string(),
            ],
            sms_senders: vec!["CBBANK".to_string(), "CBPAY".to_string()],
            capability: WalletCapability {
                exposes_memo_in_push: false,
                supports_sms_fallback: true,
            },
        });
        reg.upsert_policy(WalletPolicy {
            wallet: WalletKind::AyaPay,
            package_names: vec!["com.ayabank.ayapay".to_string()],
            allowed_cert_sha256: vec![
                "4444444444444444444444444444444444444444444444444444444444444444".to_string(),
            ],
            sms_senders: vec!["AYAPAY".to_string(), "AYABANK".to_string()],
            capability: WalletCapability {
                exposes_memo_in_push: false,
                supports_sms_fallback: true,
            },
        });
        reg.upsert_policy(WalletPolicy {
            wallet: WalletKind::UabPay,
            package_names: vec!["com.uab.uabpay".to_string()],
            allowed_cert_sha256: vec![
                "5555555555555555555555555555555555555555555555555555555555555555".to_string(),
            ],
            sms_senders: vec!["UABPAY".to_string()],
            capability: WalletCapability {
                exposes_memo_in_push: false,
                supports_sms_fallback: true,
            },
        });
        reg.upsert_policy(WalletPolicy {
            wallet: WalletKind::YomaBank,
            package_names: vec!["com.yomabank.next".to_string()],
            allowed_cert_sha256: vec![
                "6666666666666666666666666666666666666666666666666666666666666666".to_string(),
            ],
            sms_senders: vec!["YOMABANK".to_string()],
            capability: WalletCapability {
                exposes_memo_in_push: false,
                supports_sms_fallback: true,
            },
        });
        reg
    }

    pub fn verify_package_cert(
        &self,
        package_name: &str,
        signer_sha256: &str,
    ) -> Result<&WalletPolicy, CertVerifyError> {
        let pkg = package_name.trim();
        let sig = signer_sha256.trim().to_ascii_lowercase();
        let policy = self
            .policies
            .values()
            .find(|p| p.package_names.iter().any(|allowed| allowed == pkg))
            .ok_or(CertVerifyError::UntrustedPackage)?;

        let valid_sig = sig.len() == 64
            && sig.bytes().all(|b| b.is_ascii_hexdigit())
            && policy.allowed_cert_sha256.iter().any(|s| s == &sig);
        if !valid_sig {
            return Err(CertVerifyError::InvalidSignature);
        }
        Ok(policy)
    }

    /// Fix #3: Rejects MSISDN phone numbers (+959 / 09 / pure long digits) and verifies whitelist.
    pub fn verify_sms_sender(&self, sender_id: &str) -> Option<&WalletPolicy> {
        let s = sender_id.trim().to_ascii_uppercase();
        if s.is_empty() || s.starts_with('+') || s.starts_with("09") || s.starts_with("959") {
            return None;
        }
        // Reject raw phone numbers (all digits length >= 7)
        if s.len() >= 7 && s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        self.policies
            .values()
            .find(|p| p.sms_senders.iter().any(|allowed| allowed == &s))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CertVerifyError {
    UntrustedPackage,
    InvalidSignature,
}
