//! Records the git commit the binary was built from (for dataset manifests).
//! MB_GIT_COMMIT from the environment wins (container builds have no .git).

use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=MB_GIT_COMMIT");
    println!("cargo:rerun-if-changed=../../.git/HEAD");
    println!("cargo:rerun-if-changed=../../.git/index");
    let commit = std::env::var("MB_GIT_COMMIT").ok().unwrap_or_else(|| {
        let run = |args: &[&str]| {
            Command::new("git")
                .args(args)
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        };
        match run(&["rev-parse", "HEAD"]) {
            Some(c) => {
                let dirty = run(&["status", "--porcelain", "--untracked-files=no"])
                    .is_some_and(|s| !s.is_empty());
                if dirty { format!("{c}-dirty") } else { c }
            }
            None => "unknown".into(),
        }
    });
    println!("cargo:rustc-env=MB_GIT_COMMIT={commit}");
}
