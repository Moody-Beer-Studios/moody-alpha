//! Moody's own signature on what it installs: ed25519 over the file's bytes, with ring. The
//! public key is built into the app (`KEY`); the private one is a secret of the release
//! workflow, and only it can sign. A downloaded file whose signature does not verify against
//! `KEY` is never run.

use ring::rand::SystemRandom;
use ring::signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey};

/// The public key releases are signed with, as `tools/update-key.sh` wrote it: 64 hex digits.
/// Empty until the key is made: no update is then installed.
pub const KEY: &str = include_str!("key.hex");

/// The length of a signature, in bytes: what a `.sig` file holds.
pub const SIG_LEN: usize = 64;

/// The built-in key's 32 bytes; None while there is none.
pub fn key() -> Option<[u8; 32]> {
    hex(KEY.trim()).and_then(|bytes| bytes.try_into().ok())
}

/// Whether `signature` is `public`'s over `bytes`.
pub fn verify(public: &[u8; 32], bytes: &[u8], signature: &[u8]) -> bool {
    signature.len() == SIG_LEN && UnparsedPublicKey::new(&ED25519, public).verify(bytes, signature).is_ok()
}

/// A new key pair: the private key as PKCS#8 (what `sign` takes), and the public key in hex.
pub fn generate() -> Result<(Vec<u8>, String), String> {
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).map_err(|_| "no key could be made".to_string())?;
    let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).map_err(|_| "the new key does not read back".to_string())?;
    Ok((pkcs8.as_ref().to_vec(), to_hex(pair.public_key().as_ref())))
}

/// Signs `bytes` with a PKCS#8 private key.
pub fn sign(pkcs8: &[u8], bytes: &[u8]) -> Result<Vec<u8>, String> {
    let pair = Ed25519KeyPair::from_pkcs8(pkcs8).map_err(|_| "that is not an ed25519 key in PKCS#8".to_string())?;
    Ok(pair.sign(bytes).as_ref().to_vec())
}

/// The public key of a PKCS#8 private key, in hex.
pub fn public_of(pkcs8: &[u8]) -> Result<String, String> {
    let pair = Ed25519KeyPair::from_pkcs8(pkcs8).map_err(|_| "that is not an ed25519 key in PKCS#8".to_string())?;
    Ok(to_hex(pair.public_key().as_ref()))
}

pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair() -> ([u8; 32], Vec<u8>) {
        let (private, public) = generate().unwrap();
        (hex(&public).unwrap().try_into().unwrap(), private)
    }

    #[test]
    fn a_signed_file_verifies_against_its_key() {
        let (public, private) = pair();
        let file = b"Moody.app, packed";
        assert!(verify(&public, file, &sign(&private, file).unwrap()));
    }

    #[test]
    fn a_changed_byte_does_not_verify() {
        let (public, private) = pair();
        let signature = sign(&private, b"Moody.app, packed").unwrap();
        assert!(!verify(&public, b"Moody.app, pecked", &signature));
    }

    #[test]
    fn another_key_does_not_verify() {
        let (_, private) = pair();
        let (other, _) = pair();
        let file = b"Moody.app, packed";
        assert!(!verify(&other, file, &sign(&private, file).unwrap()));
    }

    #[test]
    fn a_signature_of_the_wrong_length_does_not_verify() {
        let (public, private) = pair();
        let mut signature = sign(&private, b"x").unwrap();
        signature.pop();
        assert!(!verify(&public, b"x", &signature));
    }

    #[test]
    fn the_public_key_is_read_back_from_the_private_one() {
        let (private, public) = generate().unwrap();
        assert_eq!(public_of(&private).unwrap(), public);
    }

    #[test]
    fn the_built_in_key_is_none_or_32_bytes() {
        assert!(KEY.trim().is_empty() || key().is_some(), "key.hex holds no key");
    }
}
