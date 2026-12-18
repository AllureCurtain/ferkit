//! Advanced Auth, PKI & Security Audit tools (`security_pro`):
//! - `oauth-pkce`: OAuth 2.0 PKCE (`code_verifier`, `S256` challenge, `state`, `nonce`) & Auth URL builder
//! - `secret-scan`: Offline secret & credential leak scanner with one-click redaction
//! - `saml-decode`: SAML 2.0 HTTP-Redirect / HTTP-POST Request & Response inspector
//! - `asn1-decode`: Recursive ASN.1 BER/DER/PEM TLV tree & OID inspector
//! - `ssh-key`: OpenSSH public key & `known_hosts` parser, SHA-256/MD5 fingerprint & Randomart

pub mod asn1_decode;
pub mod oauth_pkce;
pub mod saml_decode;
pub mod secret_scan;
pub mod ssh_key;

pub use asn1_decode::Asn1DecodeTool;
pub use oauth_pkce::OauthPkceTool;
pub use saml_decode::SamlDecodeTool;
pub use secret_scan::SecretScanTool;
pub use ssh_key::SshKeyTool;
