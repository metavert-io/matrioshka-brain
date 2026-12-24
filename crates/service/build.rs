//! Records the git commit the brain was built from and when, for
//! `GET /api/version` (the community edition's deploy check reads it), the
//! way `crates/cli/build.rs` does for `mb`. MB_GIT_COMMIT from the
//! environment wins (container builds have no .git). MB_BUILT_AT (RFC 3339)
//! from the environment wins too; else a container build (MB_GIT_COMMIT set)
//! records the time this script ran, and a local build records none (so it
//! doesn't rebuild the crate every time).

use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    println!("cargo:rerun-if-env-changed=MB_GIT_COMMIT");
    println!("cargo:rerun-if-env-changed=MB_BUILT_AT");
    println!("cargo:rerun-if-changed=../../.git/HEAD");
    println!("cargo:rerun-if-changed=../../.git/index");
    let run = |args: &[&str]| {
        Command::new("git")
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    let given = std::env::var("MB_GIT_COMMIT")
        .ok()
        .filter(|c| !c.trim().is_empty());
    let commit = given
        .clone()
        .unwrap_or_else(|| match run(&["rev-parse", "HEAD"]) {
            Some(c) => {
                let dirty = run(&["status", "--porcelain", "--untracked-files=no"])
                    .is_some_and(|s| !s.is_empty());
                if dirty { format!("{c}-dirty") } else { c }
            }
            None => "unknown".into(),
        });
    println!("cargo:rustc-env=MB_GIT_COMMIT={}", commit.trim());
    let built_at = std::env::var("MB_BUILT_AT")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            if given.is_none() {
                return String::new();
            }
            let secs = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            rfc3339(secs)
        });
    println!("cargo:rustc-env=MB_BUILT_AT={}", built_at.trim());
}

/// UNIX seconds as `YYYY-MM-DDTHH:MM:SSZ` (a build script has no chrono).
fn rfc3339(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Howard Hinnant's civil-from-days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem / 60) % 60,
        rem % 60
    )
}
