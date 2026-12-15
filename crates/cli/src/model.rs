//! `mb model`: the model registry. `import` sends an artifact folder (the
//! trainer's `OUT/model/`) to the brain, which checks it against the feature
//! registry and its test vectors; the owner token or an agent key with the
//! propose scope may import and enter; promoting and retiring are the
//! owner's. `stage` (owner) uploads a folder without importing it, for an
//! agent without a shell to import by hash (`import --staged <hash>`, or the
//! agent action `model.import {"staged": …}`); `staged` lists what is
//! waiting. Everything is paper.

use std::path::{Path, PathBuf};

use anyhow::Context;
use base64::Engine as _;
use clap::Subcommand;
use serde_json::{Value, json};

use crate::{Api, print};

const MANIFEST: &str = "manifest.toml";
const MODEL: &str = "model.bin";
const VECTORS: &str = "test_vectors.json";

#[derive(Subcommand)]
pub enum ModelCmd {
    /// Import an artifact folder (manifest.toml, model.bin, test_vectors.json)
    /// as a candidate, or a staged artifact by its hash (--staged).
    /// Importing the same files again changes nothing.
    Import {
        #[arg(required_unless_present = "staged", conflicts_with = "staged")]
        dir: Option<PathBuf>,
        /// The hash of a staged artifact (`mb model staged`), or a unique
        /// prefix of 8+ characters.
        #[arg(long)]
        staged: Option<String>,
    },
    /// Stage an artifact folder for agents to import (owner): the brain
    /// keeps the exact files for 7 days without importing them; an agent
    /// imports them by hash. Staging the same files again changes nothing.
    Stage { dir: PathBuf },
    /// The artifacts staged for import, newest first.
    Staged,
    /// The registry, newest stage change first.
    List {
        /// candidate, trial, promoted or retired.
        #[arg(long)]
        stage: Option<String>,
        #[arg(long, default_value_t = 50)]
        limit: i64,
    },
    /// One model: provenance, stage history, its policies, whether the
    /// stored artifact still verifies. A unique 8+ character prefix works.
    Show { hash: String },
    /// Enter a model in the paper tournament: propose a paper policy for a
    /// pool that enters when the model's score >= θ (the proposal checks
    /// apply; accepted, the model moves to trial).
    Enter {
        hash: String,
        #[arg(long)]
        pool: String,
        /// Default: the θ in the model's provenance.
        #[arg(long)]
        threshold: Option<f64>,
        /// Template for exits, size and limits (default: the model's own).
        #[arg(long)]
        template: Option<String>,
        #[arg(long)]
        expiry_h: Option<f64>,
        /// Check and replay only.
        #[arg(long)]
        dry_run: bool,
    },
    /// The paper tournament: entrants (models in trial, rule-search
    /// candidates) with their standings, the incumbent and promoted models.
    Tournament,
    /// Promote a model in trial (owner).
    Promote {
        hash: String,
        #[arg(long)]
        reason: String,
    },
    /// Retire a model (owner); its active policies are suspended.
    Retire {
        hash: String,
        #[arg(long)]
        reason: String,
    },
}

/// The import request for an artifact folder: the files' exact bytes.
pub fn import_body(dir: &Path) -> anyhow::Result<Value> {
    let read = |f: &str| {
        std::fs::read_to_string(dir.join(f))
            .with_context(|| format!("reading {}", dir.join(f).display()))
    };
    let mut body = json!({
        "manifest_toml": read(MANIFEST)?,
        "test_vectors_json": read(VECTORS)?,
    });
    match std::fs::read(dir.join(MODEL)) {
        Ok(b) => {
            body["model_bin_base64"] = json!(base64::engine::general_purpose::STANDARD.encode(b))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e).with_context(|| format!("reading {}", dir.join(MODEL).display())),
    }
    Ok(body)
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("-")
}

fn print_row(x: &Value) {
    println!(
        "{:<16} {:<9} {:<26} {:<5} θ {:<6} {:<10} {}",
        &s(&x["hash"])[..s(&x["hash"]).len().min(16)],
        s(&x["stage"]),
        s(&x["name"]),
        s(&x["format"]),
        x["threshold"]
            .as_f64()
            .map(|t| t.to_string())
            .unwrap_or("-".into()),
        s(&x["template"]),
        s(&x["imported_by"]),
    );
}

/// One entrant's standings in two lines.
fn print_standing(st: &Value) {
    let both = |b: &Value| {
        format!(
            "{} SOL / {} USDC",
            b["sol"]
                .as_f64()
                .map_or("n/a".into(), |x| format!("{x:+.4}")),
            b["usdc"]
                .as_f64()
                .map_or("n/a".into(), |x| format!("{x:+.2}"))
        )
    };
    println!(
        "    live: {} trades over {:.1} days, {}; {}",
        st["trades"],
        st["days"].as_f64().unwrap_or(0.0),
        both(&st["pnl"]),
        s(&st["eligibility"])
    );
    let x = &st["stressed_p90"];
    if x.is_null() {
        println!("    stressed: not computed yet (the brain judges hourly)");
    } else if let Some(e) = x["error"].as_str() {
        println!("    stressed: {e}");
    } else {
        println!(
            "    stressed at {} s: {} trades, {}",
            x["delay_s"],
            x["trades"],
            both(x)
        );
    }
    for k in ["promotion", "demotion"] {
        if let Some(r) = st[k]["reason"].as_str() {
            println!("    {k}: {r}");
        }
    }
}

pub async fn model(api: &Api, json: bool, cmd: ModelCmd) -> anyhow::Result<()> {
    match cmd {
        ModelCmd::Import { dir, staged } => {
            let body = match (dir, staged) {
                (_, Some(h)) => json!({ "staged": h }),
                (Some(d), None) => import_body(&d)?,
                (None, None) => anyhow::bail!("give a folder or --staged <hash>"),
            };
            let v = api.post("/models/import", body).await?;
            print(json, &v, |v| {
                println!(
                    "{} {} ({}): {}",
                    if v["new"] == json!(true) {
                        "imported"
                    } else {
                        "already registered"
                    },
                    s(&v["hash"]),
                    s(&v["name"]),
                    s(&v["stage"])
                );
                for (k, c) in v["checks"].as_object().into_iter().flatten() {
                    println!("  {k}: {}", s(c));
                }
                println!("next: {}", s(&v["next"]));
            });
        }
        ModelCmd::Stage { dir } => {
            let v = api.post("/models/staged", import_body(&dir)?).await?;
            print(json, &v, |v| {
                println!(
                    "{} {} ({}, {}, {} bytes), kept until {}",
                    if v["new"] == json!(true) {
                        "staged"
                    } else {
                        "already staged"
                    },
                    s(&v["hash"]),
                    s(&v["name"]),
                    s(&v["kind"]),
                    v["size"],
                    s(&v["expires_at"])
                );
                println!("next: {}", s(&v["next"]));
            });
        }
        ModelCmd::Staged => {
            let v = api.get("/models/staged").await?;
            print(json, &v, |v| {
                println!("STAGED FOR IMPORT (kept {} days)", v["keep_days"]);
                for x in v["staged"].as_array().into_iter().flatten() {
                    println!(
                        "{:<16} {:<26} {:<6} {:>9} B  staged {}  registry {}  {}",
                        &s(&x["hash"])[..s(&x["hash"]).len().min(16)],
                        s(&x["name"]),
                        s(&x["kind"]),
                        x["size"],
                        s(&x["staged_at"]),
                        if x["registry_matches"] == json!(true) {
                            "matches"
                        } else {
                            "DIFFERS"
                        },
                        if x["imported"] == json!(true) {
                            "imported"
                        } else {
                            "not imported"
                        }
                    );
                }
            });
        }
        ModelCmd::List { stage, limit } => {
            let mut q = format!("/models?limit={limit}");
            if let Some(st) = stage {
                q.push_str(&format!("&stage={st}"));
            }
            let v = api.get(&q).await?;
            print(json, &v, |v| {
                println!("MODELS (paper)");
                for x in v["models"].as_array().into_iter().flatten() {
                    print_row(x);
                }
            });
        }
        ModelCmd::Show { hash } => {
            let v = api.get(&format!("/models/{hash}")).await?;
            print(json, &v, |v| {
                println!(
                    "{} {} ({}), {}",
                    s(&v["hash"]),
                    s(&v["name"]),
                    s(&v["format"]),
                    s(&v["stage"])
                );
                println!(
                    "inputs {}  θ {}  registry {}  artifact {}",
                    v["inputs"].as_array().map_or(0, |a| a.len()),
                    v["threshold"],
                    if v["registry"]["matches"] == json!(true) {
                        "matches"
                    } else {
                        "DIFFERS"
                    },
                    if v["artifact"]["verified"] == json!(true) {
                        "verified".to_string()
                    } else {
                        format!("NOT VERIFIED: {}", s(&v["artifact"]["error"]))
                    }
                );
                let p = &v["provenance"];
                println!(
                    "trained on {} rows ({} for the model), {} folds, template {}, {}",
                    p["rows"],
                    p["train_rows"],
                    p["folds"],
                    s(&p["template"]),
                    s(&p["currency"])
                );
                println!("history");
                for c in v["history"].as_array().into_iter().flatten() {
                    println!(
                        "  {}  {} -> {}  by {}: {}",
                        s(&c["at"]),
                        c["from_stage"].as_str().unwrap_or("(import)"),
                        s(&c["to_stage"]),
                        s(&c["author"]),
                        s(&c["reason"])
                    );
                }
                println!("policies (paper)");
                for x in v["policies"].as_array().into_iter().flatten() {
                    println!("  {} v{}  {}", s(&x["name"]), x["version"], s(&x["state"]));
                }
            });
        }
        ModelCmd::Enter {
            hash,
            pool,
            threshold,
            template,
            expiry_h,
            dry_run,
        } => {
            let mut args = json!({"hash": hash, "pool": pool, "dry_run": dry_run});
            if let Some(t) = threshold {
                args["threshold"] = json!(t);
            }
            if let Some(t) = template {
                args["template"] = json!(t);
            }
            if let Some(e) = expiry_h {
                args["expiry_h"] = json!(e);
            }
            let v = api
                .post("/agent/run", json!({"action": "model.enter", "args": args}))
                .await?;
            print(json, &v, |v| {
                println!(
                    "{} {} (paper){}",
                    s(&v["name"]),
                    if v["accepted"] == json!(true) {
                        "accepted"
                    } else {
                        "not accepted"
                    },
                    v["proposal"]
                        .as_i64()
                        .map(|p| format!(", proposal {p}"))
                        .unwrap_or_default()
                );
                for c in v["checks"].as_array().into_iter().flatten() {
                    println!(
                        "  {} {:<12} {}",
                        if c["pass"] == json!(true) {
                            "ok  "
                        } else {
                            "FAIL"
                        },
                        s(&c["check"]),
                        s(&c["detail"])
                    );
                }
                for w in v["warnings"].as_array().into_iter().flatten() {
                    println!("  warning: {}", s(w));
                }
            });
        }
        ModelCmd::Tournament => {
            let v = api.get("/tournament").await?;
            print(json, &v, |v| {
                println!(
                    "TOURNAMENT (paper): {} of {} places taken; judged in {}; incumbent {}",
                    v["places_taken"],
                    v["max_entrants"],
                    s(&v["currency"]),
                    s(&v["incumbent"]["policy"])
                );
                let r = &v["rules"];
                println!(
                    "  eligible after {} closed trades and {} days; promotion on the stressed replay at the p90 delay ({} s), {}% lower bound after a {}% total-loss tail, beating the incumbent",
                    r["min_trades"],
                    r["min_days"],
                    r["p90_delay_s"],
                    r["confidence"].as_f64().unwrap_or(0.0) * 100.0,
                    r["tail_loss_rate"].as_f64().unwrap_or(0.0) * 100.0
                );
                for (title, key) in [("entrants", "entrants"), ("promoted", "promoted")] {
                    let xs = v[key].as_array().cloned().unwrap_or_default();
                    if xs.is_empty() {
                        continue;
                    }
                    println!("{title}:");
                    for x in &xs {
                        print_row(x);
                        print_standing(&x["standings"]);
                        for p in x["policies"].as_array().into_iter().flatten() {
                            println!(
                                "    {} v{}  {}",
                                s(&p["name"]),
                                p["version"],
                                s(&p["state"])
                            );
                        }
                    }
                }
            });
        }
        ModelCmd::Promote { hash, reason } => stage(api, json, &hash, "promote", &reason).await?,
        ModelCmd::Retire { hash, reason } => stage(api, json, &hash, "retire", &reason).await?,
    }
    Ok(())
}

/// Promote or retire (owner).
async fn stage(
    api: &Api,
    json: bool,
    hash: &str,
    action: &str,
    reason: &str,
) -> anyhow::Result<()> {
    let v = api
        .post(
            &format!("/models/{hash}/{action}"),
            json!({"reason": reason}),
        )
        .await?;
    if crate::approvals::awaiting(json, &v) {
        return Ok(());
    }
    print(json, &v, |v| {
        println!("{} {} -> {}", s(&v["hash"]), s(&v["from"]), s(&v["stage"]));
        for p in v["policies_suspended"].as_array().into_iter().flatten() {
            println!("  suspended {}", s(p));
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_import_body_carries_the_files_exact_bytes() {
        let fixture =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../trainer/fixtures/model");
        let b = import_body(&fixture).unwrap();
        let model = base64::engine::general_purpose::STANDARD
            .decode(b["model_bin_base64"].as_str().unwrap())
            .unwrap();
        assert_eq!(model, std::fs::read(fixture.join(MODEL)).unwrap());
        assert_eq!(
            b["manifest_toml"].as_str().unwrap().as_bytes(),
            std::fs::read(fixture.join(MANIFEST)).unwrap()
        );
        assert_eq!(
            b["test_vectors_json"].as_str().unwrap().as_bytes(),
            std::fs::read(fixture.join(VECTORS)).unwrap()
        );
        // A rules model has no model.bin; a folder without a manifest fails.
        let t = tempfile::tempdir().unwrap();
        std::fs::copy(fixture.join(MANIFEST), t.path().join(MANIFEST)).unwrap();
        std::fs::copy(fixture.join(VECTORS), t.path().join(VECTORS)).unwrap();
        assert!(
            import_body(t.path())
                .unwrap()
                .get("model_bin_base64")
                .is_none()
        );
        std::fs::remove_file(t.path().join(MANIFEST)).unwrap();
        assert!(import_body(t.path()).is_err());
    }

    #[test]
    fn import_takes_a_folder_or_a_staged_hash_and_stage_takes_a_folder() {
        use clap::Parser;
        #[derive(Parser)]
        struct T {
            #[command(subcommand)]
            cmd: ModelCmd,
        }
        let p = |a: &[&str]| T::try_parse_from(std::iter::once("mb").chain(a.iter().copied()));
        assert!(matches!(
            p(&["import", "--staged", "abcdef0123"]).unwrap().cmd,
            ModelCmd::Import {
                dir: None,
                staged: Some(_)
            }
        ));
        assert!(matches!(
            p(&["import", "out/model"]).unwrap().cmd,
            ModelCmd::Import {
                dir: Some(_),
                staged: None
            }
        ));
        assert!(p(&["import"]).is_err(), "one of the two is required");
        assert!(p(&["import", "out/model", "--staged", "abcdef0123"]).is_err());
        assert!(matches!(
            p(&["stage", "out/model"]).unwrap().cmd,
            ModelCmd::Stage { .. }
        ));
        assert!(matches!(p(&["staged"]).unwrap().cmd, ModelCmd::Staged));
    }
}
