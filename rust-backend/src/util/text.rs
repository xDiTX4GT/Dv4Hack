use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

/// Python's `" ".join(text.split())[:200]` but char-based so non-ASCII input
/// cannot panic or split a code point.
pub fn snippet(text: &str) -> String {
    let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_chars(&normalized, 200)
}

pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

/// Constant-time string comparison. Both inputs are hashed first so lengths
/// do not leak through the comparison.
pub fn ct_eq(left: &str, right: &str) -> bool {
    let digest = Sha256::digest(left.as_bytes());
    let right_digest = Sha256::digest(right.as_bytes());
    digest[..].ct_eq(&right_digest[..]).into()
}

/// Parses an Authorization header the way the public API expects:
/// case-insensitive `Bearer ` prefix, stripped once, then trimmed. A header
/// without the prefix is treated as a bare token (the old implementation used
/// the raw value in that case).
pub fn token_from_authorization(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("bearer "))
    {
        trimmed[7..].trim().to_string()
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::{snippet, token_from_authorization, truncate_chars};

    #[test]
    fn normalizes_whitespace_and_limits_chars() {
        assert_eq!(snippet(" a\n\tb   c "), "a b c");
        assert_eq!(truncate_chars("漢字abc", 2), "漢字");
    }

    #[test]
    fn parses_bearer_tokens() {
        assert_eq!(token_from_authorization("Bearer abc"), "abc");
        assert_eq!(token_from_authorization("bearer   abc  "), "abc");
        assert_eq!(token_from_authorization("abc"), "abc");
        assert_eq!(token_from_authorization("Bearer Bearer abc"), "Bearer abc");
    }
}
