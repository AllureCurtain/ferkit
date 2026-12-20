//! Auth, hashing, certificates & security tools.

pub mod aes_gcm;
pub mod asn1_decode;
pub mod basic_auth;
pub mod hash;
pub mod jwt;
pub mod jwt_sign;
pub mod kdf_derive;
pub mod keygen;
pub mod oauth_pkce;
pub mod password;
pub mod pem_jwk;
pub mod saml_decode;
pub mod secret_scan;
pub mod ssh_key;
pub mod totp;
pub mod webhook;
pub mod x509;

pub use aes_gcm::AesGcmTool;
pub use asn1_decode::Asn1DecodeTool;
pub use basic_auth::BasicAuthTool;
pub use hash::HashTool;
pub use jwt::JwtDecodeTool;
pub use jwt_sign::JwtSignTool;
pub use kdf_derive::KdfDeriveTool;
pub use keygen::KeygenTool;
pub use oauth_pkce::OauthPkceTool;
pub use password::PasswordHashTool;
pub use pem_jwk::PemJwkTool;
pub use saml_decode::SamlDecodeTool;
pub use secret_scan::SecretScanTool;
pub use ssh_key::SshKeyTool;
pub use totp::TotpTool;
pub use webhook::WebhookVerifyTool;
pub use x509::X509DecodeTool;

use crate::registry::ToolRegistry;

/// Registers this category's tools into `registry`.
pub fn register(registry: &mut ToolRegistry) {
    registry.register(x509::X509DecodeTool);
    registry.register(asn1_decode::Asn1DecodeTool);
    registry.register(ssh_key::SshKeyTool);
    registry.register(jwt::JwtDecodeTool);
    registry.register(jwt_sign::JwtSignTool);
    registry.register(saml_decode::SamlDecodeTool);
    registry.register(oauth_pkce::OauthPkceTool);
    registry.register(secret_scan::SecretScanTool);
    registry.register(hash::HashTool);
    registry.register(password::PasswordHashTool);
    registry.register(aes_gcm::AesGcmTool);
    registry.register(totp::TotpTool);
    registry.register(webhook::WebhookVerifyTool);
    registry.register(keygen::KeygenTool);
    registry.register(pem_jwk::PemJwkTool);
    registry.register(basic_auth::BasicAuthTool);
    registry.register(kdf_derive::KdfDeriveTool);
}
