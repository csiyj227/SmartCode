/// Hashing utilities using SHA-256.

use sha2::{Sha256, Digest};

/// Compute the SHA-256 hex digest of a byte slice.
pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    let result = hasher.finalize();
    hex_encode(&result)
}

/// Compute a content hash suitable for file deduplication.
/// Prepends the length as a prefix to avoid collisions between similar content.
pub fn content_hash(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data.len().to_le_bytes());
    hasher.update(data);
    let result = hasher.finalize();
    hex_encode(&result)
}

/// Return the first 8 characters of the SHA-256 hex digest.
pub fn short_hash(data: &[u8]) -> String {
    let full = sha256_hex(data);
    full[..8].to_string()
}

/// Compute SHA-256 hex digest of a string.
pub fn sha256_hex_str(s: &str) -> String {
    sha256_hex(s.as_bytes())
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sha256_hex_known() {
        // SHA-256 of empty string
        let hash = sha256_hex(b"");
        assert_eq!(
            hash,
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn test_sha256_hex_hello() {
        let hash = sha256_hex(b"hello");
        assert_eq!(
            hash,
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
    }

    #[test]
    fn test_short_hash_length() {
        let h = short_hash(b"test data");
        assert_eq!(h.len(), 8);
    }

    #[test]
    fn test_content_hash_differs_from_sha256() {
        let data = b"hello";
        assert_ne!(sha256_hex(data), content_hash(data));
    }

    #[test]
    fn test_content_hash_deterministic() {
        let h1 = content_hash(b"same input");
        let h2 = content_hash(b"same input");
        assert_eq!(h1, h2);
    }

    #[test]
    fn test_sha256_hex_str() {
        assert_eq!(sha256_hex_str("hello"), sha256_hex(b"hello"));
    }
}
