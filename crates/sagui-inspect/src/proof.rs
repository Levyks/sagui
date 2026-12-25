//! Proves the knowledge of a key without telling it.

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

/// The HMAC of `parts` with `key`, in hexadecimal.
pub fn prove(key: &str, parts: &[&str]) -> String {
    let mut mac =
        Hmac::<Sha256>::new_from_slice(key.as_bytes()).expect("an HMAC takes keys of any length");
    for part in parts {
        // With its length, so that other parts cannot make the same text.
        mac.update(&(part.len() as u64).to_le_bytes());
        mac.update(part.as_bytes());
    }
    mac.finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The key of a page from now on, with its name. Both sides make it for themselves from
/// the key of a link, which is then used up.
pub fn next_key(key: &str, page: &str, bridge: &str) -> (String, String) {
    let mut name = prove(key, &["name", page, bridge]);
    name.truncate(24);
    (name, prove(key, &["next", page, bridge]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_the_known_hmac_and_tells_parts_apart() {
        // The published value for an empty key and message.
        assert_eq!(
            prove("", &[]),
            "b613679a0814d9ec772f95d778c35fc5ff1697c493715653c6c712144292c5ad"
        );
        assert_ne!(prove("k", &["ab", "c"]), prove("k", &["a", "bc"]));
        assert_ne!(prove("k", &["a"]), prove("l", &["a"]));
        assert_eq!(next_key("k", "p", "b"), next_key("k", "p", "b"));
    }
}
