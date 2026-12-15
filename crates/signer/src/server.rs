//! The Unix socket: JSON lines in, JSON lines out, one task per connection.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;

use crate::Signer;

/// Longest request line accepted (a transaction is at most 1232 bytes).
const MAX_LINE: usize = 64 * 1024;

/// Binds `path` (replacing a stale socket), restricts it to the owner
/// (0600) and serves until the process ends.
pub async fn serve(signer: Arc<Signer>, path: &Path) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    if path.exists() {
        std::fs::remove_file(path).with_context(|| format!("removing {}", path.display()))?;
    }
    // Bind under a temporary name, restrict it, then move it into place:
    // the socket never exists at `path` with a looser mode.
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    let listener =
        UnixListener::bind(&tmp).with_context(|| format!("binding {}", tmp.display()))?;
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
    std::fs::rename(&tmp, path)
        .with_context(|| format!("moving the socket to {}", path.display()))?;
    loop {
        let (stream, _) = listener.accept().await?;
        let signer = signer.clone();
        tokio::spawn(async move {
            let (r, mut w) = stream.into_split();
            let mut lines = BufReader::new(r);
            let mut line = String::new();
            loop {
                line.clear();
                match (&mut lines)
                    .take(MAX_LINE as u64)
                    .read_line(&mut line)
                    .await
                {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                if !line.ends_with('\n') && line.len() >= MAX_LINE {
                    let _ = w
                        .write_all(b"{\"ok\":false,\"error\":\"request too long\"}\n")
                        .await;
                    break;
                }
                let s = signer.clone();
                let req = std::mem::take(&mut line);
                let resp = tokio::task::spawn_blocking(move || s.handle(req.trim_end()))
                    .await
                    .unwrap_or_else(
                        |_| serde_json::json!({"ok": false, "error": "internal error"}),
                    );
                let mut out = resp.to_string();
                out.push('\n');
                if w.write_all(out.as_bytes()).await.is_err() {
                    break;
                }
            }
        });
    }
}
