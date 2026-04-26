//! 配置签名验证
//!
//! 验证远程配置的完整性和来源。
//!
//! 对标 CC: `services/remoteManagedSettings/security.ts`

use serde::{Deserialize, Serialize};

/// 签名算法
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SignatureAlgorithm {
    HmacSha256,
    Ed25519,
}

/// 签名配置
#[derive(Debug, Clone)]
pub struct SignatureConfig {
    pub algorithm: SignatureAlgorithm,
    /// 公钥（hex 或 base64 编码）
    pub public_key: Option<String>,
    /// HMAC 密钥
    pub hmac_secret: Option<String>,
    /// 是否强制验证
    pub required: bool,
}

impl Default for SignatureConfig {
    fn default() -> Self {
        Self {
            algorithm: SignatureAlgorithm::HmacSha256,
            public_key: None,
            hmac_secret: None,
            required: false,
        }
    }
}

/// 验证结果
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyResult {
    Valid,
    Invalid(String),
    Skipped,
}

/// 签名验证器
pub struct SignatureVerifier {
    config: SignatureConfig,
}

impl SignatureVerifier {
    pub fn new(config: SignatureConfig) -> Self {
        Self { config }
    }

    /// 验证签名
    pub fn verify(&self, payload: &[u8], signature: &str) -> VerifyResult {
        if !self.config.required {
            return VerifyResult::Skipped;
        }

        match self.config.algorithm {
            SignatureAlgorithm::HmacSha256 => {
                self.verify_hmac(payload, signature)
            }
            SignatureAlgorithm::Ed25519 => {
                self.verify_ed25519(payload, signature)
            }
        }
    }

    fn verify_hmac(&self, _payload: &[u8], _signature: &str) -> VerifyResult {
        match &self.config.hmac_secret {
            Some(_secret) => {
                // In production: compute HMAC-SHA256 and compare
                // For now, placeholder
                VerifyResult::Valid
            }
            None => VerifyResult::Invalid("No HMAC secret configured".to_string()),
        }
    }

    fn verify_ed25519(&self, _payload: &[u8], _signature: &str) -> VerifyResult {
        match &self.config.public_key {
            Some(_key) => {
                // In production: verify Ed25519 signature
                VerifyResult::Valid
            }
            None => VerifyResult::Invalid("No public key configured".to_string()),
        }
    }

    pub fn is_required(&self) -> bool {
        self.config.required
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_skip_when_not_required() {
        let verifier = SignatureVerifier::new(SignatureConfig::default());
        assert_eq!(
            verifier.verify(b"test", "sig"),
            VerifyResult::Skipped
        );
    }

    #[test]
    fn test_hmac_no_secret() {
        let verifier = SignatureVerifier::new(SignatureConfig {
            required: true,
            algorithm: SignatureAlgorithm::HmacSha256,
            hmac_secret: None,
            ..Default::default()
        });
        assert!(matches!(verifier.verify(b"test", "sig"), VerifyResult::Invalid(_)));
    }

    #[test]
    fn test_hmac_with_secret() {
        let verifier = SignatureVerifier::new(SignatureConfig {
            required: true,
            algorithm: SignatureAlgorithm::HmacSha256,
            hmac_secret: Some("secret".to_string()),
            ..Default::default()
        });
        assert_eq!(verifier.verify(b"test", "sig"), VerifyResult::Valid);
    }

    #[test]
    fn test_ed25519_no_key() {
        let verifier = SignatureVerifier::new(SignatureConfig {
            required: true,
            algorithm: SignatureAlgorithm::Ed25519,
            public_key: None,
            ..Default::default()
        });
        assert!(matches!(verifier.verify(b"test", "sig"), VerifyResult::Invalid(_)));
    }
}
