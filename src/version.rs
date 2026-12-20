//! Version numbers as published in release tags (`v0.1.10`).

/// The numeric parts of a version such as `0.1.10` or `v0.1.10`. Anything after
/// the numbers (`-beta`) is ignored; text that is not a version gives `None`.
pub fn parse(text: &str) -> Option<Vec<u64>> {
    let text = text.trim();
    let text = text.strip_prefix(['v', 'V']).unwrap_or(text);
    let numeric = text.split(['-', '+', ' ']).next()?;
    let parts: Option<Vec<u64>> = numeric.split('.').map(|part| part.parse().ok()).collect();
    parts.filter(|parts| !parts.is_empty())
}

/// Whether `candidate` is a later version than `current`. Text that cannot be
/// read as a version is never newer.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    let (Some(mut a), Some(mut b)) = (parse(candidate), parse(current)) else { return false };
    let len = a.len().max(b.len());
    a.resize(len, 0);
    b.resize(len, 0);
    a > b
}

/// The version without its leading `v`.
pub fn display(tag: &str) -> &str {
    let tag = tag.trim();
    tag.strip_prefix(['v', 'V']).unwrap_or(tag)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_numerically() {
        assert!(is_newer("v0.1.10", "0.1.9"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(is_newer("0.2.0-beta", "0.1.9"));
        assert!(!is_newer("0.1.9", "0.1.9"));
        assert!(!is_newer("0.1", "0.1.0"));
        assert!(!is_newer("0.1.8", "0.1.9"));
    }

    #[test]
    fn rejects_text_that_is_not_a_version() {
        assert_eq!(parse("ultima"), None);
        assert_eq!(parse(""), None);
        assert!(!is_newer("nightly", "0.1.0"));
        assert_eq!(display("v0.1.6"), "0.1.6");
    }
}
