//! Versión y trazabilidad del binario (O2).
//!
//! `SENTINUX_GIT_COMMIT` y `SENTINUX_BUILD_DATE` los fija `build.rs`.
//! El protocolo del agente (`/api/version`) y `--version` leen de aquí.

/// Versión del crate (Cargo.toml).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// sha de 12 caracteres del commit compilado, o "unknown".
pub const GIT_COMMIT: &str = env!("SENTINUX_GIT_COMMIT");
/// Fecha UTC de compilación (YYYY-MM-DD).
pub const BUILD_DATE: &str = env!("SENTINUX_BUILD_DATE");

/// `0.2.1+<sha12>` (o `0.2.1+unknown`).
pub fn version_string() -> String {
    format!("{VERSION}+{GIT_COMMIT}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_string_lleva_el_commit() {
        let v = version_string();
        assert!(v.starts_with(VERSION));
        assert_eq!(v, format!("{VERSION}+{GIT_COMMIT}"));
    }

    #[test]
    fn commit_es_hex_de_12_o_unknown() {
        assert!(
            GIT_COMMIT == "unknown"
                || (GIT_COMMIT.len() == 12 && GIT_COMMIT.bytes().all(|b| b.is_ascii_hexdigit()))
        );
    }

    #[test]
    fn fecha_tiene_formato_iso() {
        let b = BUILD_DATE.as_bytes();
        assert_eq!(b.len(), 10);
        assert_eq!((b[4], b[7]), (b'-', b'-'));
    }
}
