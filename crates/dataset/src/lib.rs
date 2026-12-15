//! Feature datasets for training and analysis.
//!
//! An export replays the event log with the same feature code that runs live
//! and writes every feature vector in a time range to Parquet, beside a
//! manifest that says exactly what the file holds: the feature registry hash,
//! the time range, the instruments, row counts, the evidence the replayed
//! events came from, the replay digest (comparable with the vectors stored
//! live) and the git commit of the code that wrote it.
//!
//! Layout of `out/`:
//! - `features.parquet`: one row per (boundary, instrument): `at` (UTC
//!   timestamp, µs), `instrument`, `pool`, `symbol`, then one `Float64`
//!   column per feature (null where the inputs were missing).
//! - `evidence.txt`: the evidence hashes behind every event the replay
//!   applied, sorted, one per line.
//! - `manifest.json`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::ops::ControlFlow;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, bail};
use arrow_array::builder::{
    Float64Builder, StringBuilder, TimestampMicrosecondBuilder, UInt32Builder,
};
use arrow_array::{ArrayRef, RecordBatch};
use arrow_schema::{DataType, Field, Schema, TimeUnit};
use mb_contracts::event::hex32;
use mb_contracts::{Body, InstrumentDef};
use mb_features::registry::{self, FEATURES};
use mb_features::replay::{self, Item};
use mb_types::Ts;
use parquet::arrow::ArrowWriter;
use parquet::basic::{Compression, ZstdLevel};
use parquet::file::properties::WriterProperties;
use serde::Serialize;

/// Rows buffered before a record batch is written.
const BATCH_ROWS: usize = 65_536;

pub const FORMAT: &str = "mb-dataset/1";

/// What to export.
pub struct Request<'a> {
    /// The brain's event log directory (`data/events`).
    pub events: &'a Path,
    pub from: Ts,
    pub to: Ts,
    /// `None` exports the whole set; otherwise these features, in registry order.
    pub features: Option<Vec<String>>,
    /// Where the files go; created if missing, and must not already hold a dataset.
    pub out: &'a Path,
    /// The commit of the code writing the export (recorded, not checked).
    pub git_commit: String,
}

#[derive(Debug, Serialize)]
pub struct Manifest {
    pub format: &'static str,
    pub feature_set: &'static str,
    /// Hash of the full registry (names, versions, inputs, windows).
    pub registry: String,
    pub engine_revision: u32,
    pub contract_version: u16,
    pub features: Vec<FeatureCol>,
    pub from: String,
    pub to: String,
    pub from_us: Ts,
    pub to_us: Ts,
    pub git_commit: String,
    pub created_at: String,
    pub rows: u64,
    pub files: Vec<FileEntry>,
    pub instruments: Vec<InstrumentEntry>,
    pub evidence: EvidenceEntry,
    pub replay: ReplayEntry,
}

#[derive(Debug, Serialize)]
pub struct FeatureCol {
    pub name: &'static str,
    pub version: u16,
    pub unit: &'static str,
    pub window_s: u32,
}

#[derive(Debug, Serialize)]
pub struct FileEntry {
    pub path: String,
    pub rows: u64,
    pub bytes: u64,
    pub blake3: String,
}

#[derive(Debug, Serialize)]
pub struct InstrumentEntry {
    pub id: u32,
    pub pool: String,
    pub base_mint: String,
    pub quote_mint: String,
    pub symbol: String,
    pub dex: String,
    pub rows: u64,
}

#[derive(Debug, Serialize)]
pub struct EvidenceEntry {
    pub file: String,
    /// Distinct stored responses behind the replayed events.
    pub count: u64,
    /// Events the replay applied that cite evidence, and those that don't
    /// (derived events such as gaps).
    pub events_with_evidence: u64,
    pub events_without_evidence: u64,
    pub blake3: String,
}

#[derive(Debug, Serialize)]
pub struct ReplayEntry {
    /// blake3 over the canonical bytes of every vector in range, in replay
    /// order, over the whole registry: the same digest `mb replay` reports,
    /// so an export can be checked against the vectors stored live.
    pub digest: String,
    pub segments: usize,
    pub events_read: u64,
    pub events_in_range: u64,
    pub vectors: u64,
    pub resets: u64,
    pub torn_tails: u64,
}

struct Writer {
    cols: Vec<usize>,
    schema: Arc<Schema>,
    inner: ArrowWriter<File>,
    at: TimestampMicrosecondBuilder,
    inst: UInt32Builder,
    pool: StringBuilder,
    symbol: StringBuilder,
    vals: Vec<Float64Builder>,
    pending: usize,
}

impl Writer {
    fn new(path: &Path, cols: Vec<usize>) -> anyhow::Result<Self> {
        let mut fields = vec![
            Field::new(
                "at",
                DataType::Timestamp(TimeUnit::Microsecond, Some("UTC".into())),
                false,
            ),
            Field::new("instrument", DataType::UInt32, false),
            Field::new("pool", DataType::Utf8, true),
            Field::new("symbol", DataType::Utf8, true),
        ];
        for &c in &cols {
            fields.push(Field::new(FEATURES[c].name, DataType::Float64, true));
        }
        let schema = Arc::new(Schema::new(fields));
        let props = WriterProperties::builder()
            .set_compression(Compression::ZSTD(ZstdLevel::try_new(3)?))
            .set_created_by(format!("matrioshka-brain {FORMAT}"))
            .build();
        let file = File::create(path).with_context(|| format!("creating {}", path.display()))?;
        let inner = ArrowWriter::try_new(file, schema.clone(), Some(props))?;
        let vals = cols.iter().map(|_| Float64Builder::new()).collect();
        Ok(Writer {
            cols,
            schema,
            inner,
            at: TimestampMicrosecondBuilder::new().with_timezone("UTC"),
            inst: UInt32Builder::new(),
            pool: StringBuilder::new(),
            symbol: StringBuilder::new(),
            vals,
            pending: 0,
        })
    }

    fn push(
        &mut self,
        v: &mb_features::FeatureVector,
        def: Option<&InstrumentDef>,
    ) -> anyhow::Result<()> {
        self.at.append_value(v.at);
        self.inst.append_value(v.instrument.0);
        match def {
            Some(d) => {
                self.pool.append_value(d.pool.to_string());
                self.symbol.append_value(&d.symbol);
            }
            None => {
                self.pool.append_null();
                self.symbol.append_null();
            }
        }
        for (b, &c) in self.vals.iter_mut().zip(&self.cols) {
            let x = v.values[c];
            if x.is_nan() {
                b.append_null();
            } else {
                b.append_value(x);
            }
        }
        self.pending += 1;
        if self.pending >= BATCH_ROWS {
            self.flush()?;
        }
        Ok(())
    }

    fn flush(&mut self) -> anyhow::Result<()> {
        if self.pending == 0 {
            return Ok(());
        }
        let mut arrays: Vec<ArrayRef> = vec![
            Arc::new(self.at.finish()),
            Arc::new(self.inst.finish()),
            Arc::new(self.pool.finish()),
            Arc::new(self.symbol.finish()),
        ];
        for b in &mut self.vals {
            arrays.push(Arc::new(b.finish()));
        }
        let batch = RecordBatch::try_new(self.schema.clone(), arrays)?;
        self.inner.write(&batch)?;
        self.pending = 0;
        Ok(())
    }

    fn close(mut self) -> anyhow::Result<()> {
        self.flush()?;
        self.inner.close()?;
        Ok(())
    }
}

fn rfc3339(t: Ts) -> String {
    chrono::DateTime::<chrono::Utc>::from_timestamp_micros(t)
        .map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Micros, true))
        .unwrap_or_default()
}

fn file_hash(path: &Path) -> anyhow::Result<(u64, String)> {
    let mut h = blake3::Hasher::new();
    h.update_reader(File::open(path)?)?;
    Ok((
        std::fs::metadata(path)?.len(),
        h.finalize().to_hex().to_string(),
    ))
}

/// UNIX seconds or RFC 3339, to microseconds.
pub fn parse_time(s: &str) -> Option<Ts> {
    if let Ok(n) = s.parse::<i64>() {
        return n.checked_mul(1_000_000);
    }
    chrono::DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|d| d.timestamp_micros())
}

/// The registry columns an export holds, in registry order.
pub fn columns(features: Option<&[String]>) -> anyhow::Result<Vec<usize>> {
    let Some(names) = features else {
        return Ok((0..FEATURES.len()).collect());
    };
    let mut cols = BTreeSet::new();
    for n in names {
        if n == registry::SET_NAME {
            cols.extend(0..FEATURES.len());
            continue;
        }
        let Some(i) = registry::index_of(n) else {
            bail!("unknown feature {n:?} (see `mb features registry`)");
        };
        cols.insert(i);
    }
    if cols.is_empty() {
        bail!("no features chosen");
    }
    Ok(cols.into_iter().collect())
}

/// Replays `[from, to]` and writes the dataset. Returns its manifest, which
/// is also written to `out/manifest.json`.
pub fn export(req: &Request<'_>) -> anyhow::Result<Manifest> {
    if req.to < req.from {
        bail!("`to` is before `from`");
    }
    let cols = columns(req.features.as_deref())?;
    std::fs::create_dir_all(req.out)?;
    let manifest_path = req.out.join("manifest.json");
    if manifest_path.exists() {
        bail!("{} already holds a dataset", req.out.display());
    }
    let parquet_path = req.out.join("features.parquet");
    let mut w = Writer::new(&parquet_path, cols.clone())?;

    let mut defs: BTreeMap<u32, InstrumentDef> = BTreeMap::new();
    let mut rows_per: BTreeMap<u32, u64> = BTreeMap::new();
    let mut evidence: BTreeSet<[u8; 32]> = BTreeSet::new();
    let (mut with_ev, mut without_ev) = (0u64, 0u64);
    let mut rows = 0u64;
    let mut err: Option<anyhow::Error> = None;

    let mut on_event = |ev: &mb_contracts::Event, defs: &mut BTreeMap<u32, InstrumentDef>| {
        if let Body::Instrument(info) = &ev.body {
            defs.insert(info.def.id.0, info.def.clone());
        }
        if ev.evidence.is_some() {
            with_ev += 1;
        } else {
            without_ev += 1;
        }
        for e in ev.evidence_refs() {
            evidence.insert(e.hash);
        }
    };
    let summary = replay::run(req.events, req.from, req.to, |it| {
        match it {
            Item::WarmUp(ev) | Item::Event(ev) => on_event(ev, &mut defs),
            Item::Vector(v) => {
                if let Err(e) = w.push(v, defs.get(&v.instrument.0)) {
                    err = Some(e);
                    return ControlFlow::Break(());
                }
                rows += 1;
                *rows_per.entry(v.instrument.0).or_default() += 1;
            }
        }
        ControlFlow::Continue(())
    })?;
    if let Some(e) = err {
        return Err(e);
    }
    w.close()?;

    let ev_path = req.out.join("evidence.txt");
    {
        let mut f = BufWriter::new(File::create(&ev_path)?);
        for h in &evidence {
            writeln!(f, "{}", hex32::encode(h))?;
        }
        f.flush()?;
    }
    let (pq_bytes, pq_hash) = file_hash(&parquet_path)?;
    let (_, ev_hash) = file_hash(&ev_path)?;

    let instruments = rows_per
        .iter()
        .map(|(&id, &n)| {
            let d = defs.get(&id);
            InstrumentEntry {
                id,
                pool: d.map(|d| d.pool.to_string()).unwrap_or_default(),
                base_mint: d.map(|d| d.base_mint.to_string()).unwrap_or_default(),
                quote_mint: d.map(|d| d.quote_mint.to_string()).unwrap_or_default(),
                symbol: d.map(|d| d.symbol.clone()).unwrap_or_default(),
                dex: d.map(|d| d.dex.clone()).unwrap_or_default(),
                rows: n,
            }
        })
        .collect();
    let m = Manifest {
        format: FORMAT,
        feature_set: registry::SET_NAME,
        registry: registry::hash_hex(),
        engine_revision: registry::ENGINE_REVISION,
        contract_version: mb_contracts::CONTRACT_VERSION,
        features: cols
            .iter()
            .map(|&c| FeatureCol {
                name: FEATURES[c].name,
                version: FEATURES[c].version,
                unit: FEATURES[c].unit,
                window_s: FEATURES[c].window_s,
            })
            .collect(),
        from: rfc3339(req.from),
        to: rfc3339(req.to),
        from_us: req.from,
        to_us: req.to,
        git_commit: req.git_commit.clone(),
        created_at: rfc3339(mb_types::now_us()),
        rows,
        files: vec![FileEntry {
            path: "features.parquet".into(),
            rows,
            bytes: pq_bytes,
            blake3: pq_hash,
        }],
        instruments,
        evidence: EvidenceEntry {
            file: "evidence.txt".into(),
            count: evidence.len() as u64,
            events_with_evidence: with_ev,
            events_without_evidence: without_ev,
            blake3: ev_hash,
        },
        replay: ReplayEntry {
            digest: summary.digest,
            segments: summary.segments,
            events_read: summary.events_read,
            events_in_range: summary.events_in_range,
            vectors: summary.vectors,
            resets: summary.resets,
            torn_tails: summary.torn_tails,
        },
    };
    let mut f = File::create(&manifest_path)?;
    serde_json::to_writer_pretty(&mut f, &m)?;
    f.write_all(b"\n")?;
    Ok(m)
}

#[cfg(test)]
mod tests;
