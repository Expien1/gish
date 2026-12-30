//! Machine-bound obfuscation for the `api_key` stored in config files.
//!
//! Stored layout: `gish-enc:<salt_unix_nanos>:<base64url(ciphertext)>`.
//! `seed = SHA256(machine_id || salt)`; the keystream block for counter `i` is
//! `SHA256(seed || i_be_u64)`; the plaintext is XORed with the keystream
//! truncated to its length. This is obfuscation, not encryption: anyone on the
//! same machine can recover the key.

use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};

/// Prefix marking a stored `api_key` as obfuscated.
pub const PREFIX: &str = "gish-enc:";

/// Whether `value` is stored in the obfuscated format (needs decryption).
pub fn is_obfuscated(value: &str) -> bool {
    value.starts_with(PREFIX)
}

/// This machine's OS machine id, used as the key for api_key obfuscation.
pub fn machine_id() -> Result<String, String> {
    machine_uid::get().map_err(|e| format!("cannot obtain machine id: {e}"))
}

/// Obfuscate `api_key` for storage, bound to `machine_id`, using the current
/// Unix nanosecond timestamp as salt.
pub fn obfuscate(api_key: &str, machine_id: &str) -> String {
    obfuscate_with_salt(api_key, machine_id, &new_salt())
}

/// Recover the plaintext `api_key` from a stored obfuscated value.
pub fn deobfuscate(stored: &str, machine_id: &str) -> Result<String, String> {
    let payload = stored
        .strip_prefix(PREFIX)
        .ok_or_else(|| format!("value does not start with `{PREFIX}`"))?;
    let (salt, encoded) = payload
        .split_once(':')
        .filter(|(salt, encoded)| !salt.is_empty() && !encoded.is_empty())
        .ok_or_else(|| {
            format!("malformed obfuscated api_key (expected `{PREFIX}<salt>:<base64url>`)")
        })?;
    let ciphertext = URL_SAFE_NO_PAD
        .decode(encoded)
        .map_err(|e| format!("malformed obfuscated api_key: {e}"))?;
    let plain = xor_keystream(&ciphertext, machine_id, salt);
    String::from_utf8(plain).map_err(|_| {
        "api_key cannot be decrypted on this machine (machine_id changed or config edited); replace it with the plaintext key".to_string()
    })
}

fn obfuscate_with_salt(api_key: &str, machine_id: &str, salt: &str) -> String {
    let ciphertext = xor_keystream(api_key.as_bytes(), machine_id, salt);
    format!("{PREFIX}{salt}:{}", URL_SAFE_NO_PAD.encode(ciphertext))
}

fn new_salt() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    nanos.to_string()
}

fn xor_keystream(input: &[u8], machine_id: &str, salt: &str) -> Vec<u8> {
    let mut seed_hasher = Sha256::new();
    seed_hasher.update(machine_id.as_bytes());
    seed_hasher.update(salt.as_bytes());
    let seed = seed_hasher.finalize();

    let mut out = Vec::with_capacity(input.len());
    for (index, chunk) in input.chunks(32).enumerate() {
        let mut hasher = Sha256::new();
        hasher.update(seed);
        hasher.update((index as u64).to_be_bytes());
        let block = hasher.finalize();
        out.extend(chunk.iter().zip(block.iter()).map(|(a, b)| a ^ b));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_long_and_short_keys() {
        for key in ["sk-1234", "sk-abcdefghijklmnopqrstuvwxyz0123456789ABCDEF"] {
            let stored = obfuscate(key, "machine-a");
            assert!(is_obfuscated(&stored));
            assert!(!stored.contains(key));
            assert_eq!(deobfuscate(&stored, "machine-a").unwrap(), key);
        }
    }

    #[test]
    fn different_machine_id_never_recovers_the_key() {
        let key = "sk-abcdefghijklmnopqrstuvwxyz0123456789ABCDEF";
        let stored = obfuscate(key, "machine-a");
        match deobfuscate(&stored, "machine-b") {
            Ok(plain) => assert_ne!(plain, key),
            Err(err) => assert!(err.contains("machine_id changed"), "{err}"),
        }
    }

    #[test]
    fn same_key_and_salt_is_deterministic_but_salt_differs() {
        let a = obfuscate_with_salt("sk-1234", "machine-a", "111");
        let b = obfuscate_with_salt("sk-1234", "machine-a", "111");
        let c = obfuscate_with_salt("sk-1234", "machine-a", "222");
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert!(a.starts_with("gish-enc:111:"));
    }

    #[test]
    fn malformed_values_are_rejected() {
        assert!(deobfuscate("gish-enc:", "m").is_err());
        assert!(deobfuscate("gish-enc:123", "m").is_err());
        assert!(deobfuscate("gish-enc:123:", "m").is_err());
        assert!(deobfuscate("gish-enc::abc", "m").is_err());
        assert!(deobfuscate("gish-enc:123:!!!!", "m").is_err());
    }
}
