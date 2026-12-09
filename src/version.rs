//! Binary version and build traceability.
//!
//! `SENTINUX_GIT_COMMIT` and `SENTINUX_BUILD_DATE` are set by `build.rs`.
//! The agent protocol (`/api/version`) and `--version` read them from here.

/// Crate version (Cargo.toml).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// 12-character sha of the built commit, or "unknown".
pub const GIT_COMMIT: &str = env!("SENTINUX_GIT_COMMIT");
/// UTC build date (YYYY-MM-DD).
pub const BUILD_DATE: &str = env!("SENTINUX_BUILD_DATE");

/// `0.2.1+<sha12>` (or `0.2.1+unknown`).
pub fn version_string() -> String {
    format!("{VERSION}+{GIT_COMMIT}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_string_includes_the_commit() {
        let v = version_string();
        assert!(v.starts_with(VERSION));
        assert_eq!(v, format!("{VERSION}+{GIT_COMMIT}"));
    }

    #[test]
    fn commit_is_12_hex_chars_or_unknown() {
        assert!(
            GIT_COMMIT == "unknown"
                || (GIT_COMMIT.len() == 12 && GIT_COMMIT.bytes().all(|b| b.is_ascii_hexdigit()))
        );
    }

    #[test]
    fn build_date_is_iso_formatted() {
        let b = BUILD_DATE.as_bytes();
        assert_eq!(b.len(), 10);
        assert_eq!((b[4], b[7]), (b'-', b'-'));
    }
}
