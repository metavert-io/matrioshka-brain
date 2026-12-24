//! Content-addressed evidence: the raw bytes of every response, compressed on
//! disk under their blake3 hash, with a metadata row in PostgreSQL.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use mb_contracts::hex32;
use serde::Serialize;
use sqlx::PgPool;

/// hash, source, endpoint, params, status, fetched_at, latency_ms, bytes, stored_bytes, items
type RecentRow = (
    Vec<u8>,
    String,
    String,
    serde_json::Value,
    i32,
    DateTime<Utc>,
    Option<i32>,
    i32,
    i32,
    i32,
);

#[derive(Clone)]
pub struct EvidenceStore {
    pg: PgPool,
    dir: PathBuf,
}

/// A response to store.
pub struct NewEvidence<'a> {
    pub source: &'a str,
    pub endpoint: &'a str,
    pub params: serde_json::Value,
    pub status: i32,
    pub fetched_at: DateTime<Utc>,
    pub latency_ms: Option<i32>,
    /// Number of items inside (e.g. messages in a stream batch).
    pub items: i32,
    pub bytes: &'a [u8],
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct EvidenceMeta {
    #[sqlx(skip)]
    pub hash_hex: String,
    pub source: String,
    pub endpoint: String,
    pub params: serde_json::Value,
    pub status: i32,
    pub fetched_at: DateTime<Utc>,
    pub latency_ms: Option<i32>,
    pub bytes: i32,
    pub stored_bytes: i32,
    pub items: i32,
}

impl EvidenceStore {
    pub fn new(pg: PgPool, dir: PathBuf) -> Self {
        EvidenceStore { pg, dir }
    }

    /// Where the blobs live (`path_for` under it).
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn path_for(dir: &Path, hash: &[u8; 32]) -> PathBuf {
        let h = hex32::encode(hash);
        dir.join(&h[0..2]).join(&h[2..4]).join(format!("{h}.zst"))
    }

    /// Stores the bytes (once per distinct content) and returns their hash.
    pub async fn put(&self, ev: NewEvidence<'_>) -> anyhow::Result<[u8; 32]> {
        let hash: [u8; 32] = *blake3::hash(ev.bytes).as_bytes();
        self.put_with_id(hash, ev).await?;
        Ok(hash)
    }

    /// Stores bytes under an id chosen in advance (stream batches).
    pub async fn put_with_id(&self, hash: [u8; 32], ev: NewEvidence<'_>) -> anyhow::Result<()> {
        let content: [u8; 32] = *blake3::hash(ev.bytes).as_bytes();
        let path = Self::path_for(&self.dir, &hash);
        let stored = if tokio::fs::try_exists(&path).await.unwrap_or(false) {
            tokio::fs::metadata(&path)
                .await
                .map(|m| m.len() as i32)
                .unwrap_or(0)
        } else {
            let bytes = ev.bytes.to_vec();
            let p = path.clone();
            tokio::task::spawn_blocking(move || -> anyhow::Result<i32> {
                let compressed = zstd::encode_all(&bytes[..], 3)?;
                std::fs::create_dir_all(p.parent().unwrap())?;
                let tmp = p.with_extension("tmp");
                std::fs::write(&tmp, &compressed)?;
                std::fs::rename(&tmp, &p)?;
                Ok(compressed.len() as i32)
            })
            .await??
        };
        sqlx::query(
            "INSERT INTO evidence (hash, content_hash, source, endpoint, params, status, fetched_at, latency_ms, bytes, stored_bytes, items)
             VALUES ($1,$11,$2,$3,$4,$5,$6,$7,$8,$9,$10) ON CONFLICT (hash) DO NOTHING",
        )
        .bind(&hash[..])
        .bind(ev.source)
        .bind(ev.endpoint)
        .bind(&ev.params)
        .bind(ev.status)
        .bind(ev.fetched_at)
        .bind(ev.latency_ms)
        .bind(ev.bytes.len() as i32)
        .bind(stored)
        .bind(ev.items)
        .bind(&content[..])
        .execute(&self.pg)
        .await?;
        Ok(())
    }

    pub async fn meta(&self, hash: &[u8; 32]) -> anyhow::Result<Option<EvidenceMeta>> {
        let row: Option<EvidenceMeta> = sqlx::query_as(
            "SELECT source, endpoint, params, status, fetched_at, latency_ms, bytes, stored_bytes, items FROM evidence WHERE hash = $1",
        )
        .bind(&hash[..])
        .fetch_optional(&self.pg)
        .await?;
        Ok(row.map(|mut m| {
            m.hash_hex = hex32::encode(hash);
            m
        }))
    }

    /// Reads the original bytes back and checks them against the stored
    /// content hash.
    pub async fn read(&self, hash: &[u8; 32]) -> anyhow::Result<Vec<u8>> {
        let (content,): (Vec<u8>,) =
            sqlx::query_as("SELECT content_hash FROM evidence WHERE hash = $1")
                .bind(&hash[..])
                .fetch_one(&self.pg)
                .await?;
        let path = Self::path_for(&self.dir, hash);
        let compressed = tokio::fs::read(&path).await?;
        let bytes =
            tokio::task::spawn_blocking(move || zstd::decode_all(&compressed[..])).await??;
        let actual = blake3::hash(&bytes);
        anyhow::ensure!(
            actual.as_bytes()[..] == content[..],
            "evidence blob does not match its recorded content hash"
        );
        Ok(bytes)
    }

    pub async fn recent(&self, limit: i64) -> anyhow::Result<Vec<EvidenceMeta>> {
        let rows: Vec<RecentRow> = sqlx::query_as(
            "SELECT hash, source, endpoint, params, status, fetched_at, latency_ms, bytes, stored_bytes, items
             FROM evidence WHERE NOT coalesce(params @> '{\"private\": true}', false)
             ORDER BY fetched_at DESC LIMIT $1",
        )
        .bind(limit)
        .fetch_all(&self.pg)
        .await?;
        Ok(rows
            .into_iter()
            .map(|r| EvidenceMeta {
                hash_hex: r.0.iter().map(|b| format!("{b:02x}")).collect(),
                source: r.1,
                endpoint: r.2,
                params: r.3,
                status: r.4,
                fetched_at: r.5,
                latency_ms: r.6,
                bytes: r.7,
                stored_bytes: r.8,
                items: r.9,
            })
            .collect())
    }
}
