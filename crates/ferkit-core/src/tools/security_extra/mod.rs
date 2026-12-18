//! Extended cryptographic, authentication, 2FA, and webhook security tools:
//! - `jwt-sign` (HS256/384/512, RS256/384/512, PS256/384/512, ES256/384, EdDSA JWT signer)
//! - `password-hash` (Argon2id PHC & Bcrypt password hasher + verifier)
//! - `aes-gcm` (AES-256-GCM authenticated encryption & decryption with Argon2id salted KDF)
//! - `totp` (RFC 6238 2FA TOTP generator & `otpauth://totp/` inspector)
//! - `webhook-verify` (Stripe, GitHub, Slack & Standard Webhooks HMAC signer & constant-time verifier)

mod aes_gcm;
mod jwt_sign;
mod password;
mod totp;
mod webhook;

pub(crate) use aes_gcm::decode_hex_clean;
pub use aes_gcm::AesGcmTool;
pub use jwt_sign::JwtSignTool;
pub use password::PasswordHashTool;
pub use totp::TotpTool;
pub use webhook::WebhookVerifyTool;
