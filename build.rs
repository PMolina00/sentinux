//! Build traceability.
//!
//! Exports to the compiler:
//!   SENTINUX_GIT_COMMIT  12-character sha, or "unknown"
//!   SENTINUX_BUILD_DATE  UTC date (YYYY-MM-DD)
//!
//! Commit source, in order of preference:
//!   1. the SENTINUX_GIT_COMMIT environment variable (set by sentinux-deploy when
//!      building from a `git archive`, which has no .git directory);
//!   2. `git rev-parse HEAD` if there is a repository;
//!   3. "unknown".
use std::process::Command;

fn sanear(s: &str) -> Option<String> {
    let s = s.trim().to_ascii_lowercase();
    if (7..=40).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(s.chars().take(12).collect())
    } else {
        None
    }
}

fn commit() -> String {
    if let Ok(v) = std::env::var("SENTINUX_GIT_COMMIT") {
        if let Some(c) = sanear(&v) {
            return c;
        }
    }
    Command::new("git")
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| sanear(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_else(|| "unknown".to_string())
}

/// UTC civil date from SOURCE_DATE_EPOCH or the clock (no dependencies).
fn fecha() -> String {
    let secs = std::env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|v| v.trim().parse::<i64>().ok())
        .or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()
                .map(|d| d.as_secs() as i64)
        })
        .unwrap_or(0);
    // Howard Hinnant's days-to-civil-date algorithm
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

fn main() {
    println!("cargo:rustc-env=SENTINUX_GIT_COMMIT={}", commit());
    println!("cargo:rustc-env=SENTINUX_BUILD_DATE={}", fecha());
    println!("cargo:rerun-if-env-changed=SENTINUX_GIT_COMMIT");
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    println!("cargo:rerun-if-changed=build.rs");
    for path in git_watch_paths(std::path::Path::new(".git")) {
        println!("cargo:rerun-if-changed={}", path.display());
    }
}

/// Git paths that change on commit and actually exist (a `rerun-if-changed`
/// on a missing path forces a rebuild every time).
/// In a worktree `.git` is a FILE ("gitdir: <path>"): HEAD lives in that
/// gitdir, while refs/ and packed-refs live in the common dir (`commondir`).
fn git_watch_paths(dot_git: &std::path::Path) -> Vec<std::path::PathBuf> {
    use std::path::PathBuf;
    let mut git_dir = dot_git.to_path_buf();
    if dot_git.is_file() {
        let Some(target) = std::fs::read_to_string(dot_git).ok().and_then(|t| {
            t.trim()
                .strip_prefix("gitdir:")
                .map(|r| r.trim().to_string())
        }) else {
            return Vec::new();
        };
        git_dir = PathBuf::from(target);
    }
    let mut common = git_dir.clone();
    if let Ok(c) = std::fs::read_to_string(git_dir.join("commondir")) {
        let c = PathBuf::from(c.trim());
        common = if c.is_absolute() { c } else { git_dir.join(c) };
    }
    [
        git_dir.join("HEAD"),
        common.join("refs"),
        common.join("packed-refs"),
    ]
    .into_iter()
    .filter(|p| p.exists())
    .collect()
}
