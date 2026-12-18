//! Additional cryptographic key generation, JWK/PEM conversion, auth, password, and KDF tools:
//! - `keygen` (Ed25519 / ECDSA P-256 / P-384 / RSA-2048/3072 PEM + OpenSSH + fingerprint)
//! - `pem-jwk` (PEM <-> JWK/JWKS converter, RFC 7638 thumbprint & PEM/CSR block inspector)
//! - `basic-auth` (HTTP Basic Authorization header encoder & decoder)
//! - `password-gen` (Strong password, API token, BIP-39 EN/ZH mnemonic & password strength audit)
//! - `kdf-derive` (PBKDF2-SHA256/512, HKDF-SHA256/512, Scrypt, Argon2id key derivation)

mod basic_auth;
mod kdf_derive;
mod keygen;
mod password_gen;
mod pem_jwk;

pub use basic_auth::BasicAuthTool;
pub use kdf_derive::KdfDeriveTool;
pub use keygen::KeygenTool;
pub use password_gen::PasswordGenTool;
pub use pem_jwk::PemJwkTool;
