//! The model staging area (7.1) against a real database: the owner stages
//! the trainer's fixture over HTTP, an agent lists it with `model.staged`
//! and imports it by hash over MCP; a file changed after staging is
//! refused; only the owner stages; the read scope can't import; staged
//! artifacts expire after 7 days while imported models stay; staging again
//! changes nothing. Runs only when `MB_TEST_DATABASE_URL` points at a
//! disposable database.

use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::agent::Actor;
use mb_service::models::ImportIn;
use mb_service::{Service, ServiceError, Status};
use mb_store::Store;
use mb_store::models as sm;
use serde_json::{Value, json};

const OWNER: &str = "owner-token-for-staging-tests-0123456789";

struct T {
    svc: Service,
    dir: tempfile::TempDir,
}

fn rand_suffix() -> String {
    let n: u64 = rand::random();
    bs58::encode(n.to_le_bytes()).into_string()
}

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../trainer/fixtures/model")
}

/// The trainer's fixture as a folder under a fresh name (the manifest is
/// part of the hash), so each test owns its artifact.
fn unique_dir() -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    for f in ["manifest.toml", "model.bin", "test_vectors.json"] {
        std::fs::copy(fixture_dir().join(f), t.path().join(f)).unwrap();
    }
    let p = t.path().join("manifest.toml");
    let m = std::fs::read_to_string(&p).unwrap().replace(
        "name = \"gbdt-net-positive\"",
        &format!("name = \"t-{}\"", rand_suffix()),
    );
    std::fs::write(&p, m).unwrap();
    t
}

/// What `mb model stage <dir>` sends: the files' exact bytes.
fn body(dir: &Path) -> Value {
    let i = ImportIn::from_dir(dir).unwrap();
    json!({"manifest_toml": i.manifest_toml, "model_bin_base64": i.model_bin_base64,
           "test_vectors_json": i.test_vectors_json})
}

fn hash_of(dir: &Path) -> String {
    ImportIn::from_dir(dir).unwrap().files().unwrap().hash_hex()
}

async fn setup() -> Option<T> {
    let url = std::env::var("MB_TEST_DATABASE_URL").ok()?;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::connect(&url, dir.path()).await.unwrap();
    store.migrate().await.unwrap();
    let gov = Arc::new(Governor::new(
        GovernorConfig {
            rpm: 10,
            daily_credits: 10.0,
            monthly_floor: 0.0,
        },
        0.0,
    ));
    let cg = CoinGecko::new("", gov, store.clone())
        .with_urls(Some("http://127.0.0.1:1"), Some("ws://127.0.0.1:1"));
    let (tx, _) = tokio::sync::broadcast::channel(16);
    let svc = Service::new(
        store,
        cg,
        OWNER,
        dir.path().to_path_buf(),
        Arc::new(RwLock::new(Status::default())),
        tx,
        Default::default(),
    );
    Some(T { svc, dir })
}

async fn key(t: &T, scope: &str) -> (String, Actor) {
    let name = format!("{scope}-{}", rand_suffix());
    let r = t
        .svc
        .run(
            &Actor::Owner,
            "keys.create",
            &json!({"name": name, "scope": scope}),
        )
        .await
        .unwrap();
    let token = r["token"].as_str().unwrap().to_string();
    let actor = t.svc.actor(Some(&token)).await.unwrap();
    (token, actor)
}

fn staging(t: &T) -> PathBuf {
    t.dir.path().join("models").join("staging")
}

async fn serve(t: &T) -> std::net::SocketAddr {
    let app = mb_service::http::router(t.svc.clone(), None);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    addr
}

async fn mcp(addr: std::net::SocketAddr, token: &str, name: &str, arguments: Value) -> Value {
    let r: Value = reqwest::Client::new()
        .post(format!("http://{addr}/mcp"))
        .bearer_auth(token)
        .json(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                      "params": {"name": name, "arguments": arguments}}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    r["result"].clone()
}

fn listed<'a>(v: &'a Value, h: &str) -> Option<&'a Value> {
    v["staged"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["hash"] == json!(h))
}

#[tokio::test]
async fn staged_over_http_listed_and_imported_by_hash_over_mcp() {
    let Some(t) = setup().await else { return };
    let addr = serve(&t).await;
    let art = unique_dir();
    let h = hash_of(art.path());
    let http = reqwest::Client::new();

    // The owner stages the folder, as `mb model stage` does.
    let r = http
        .post(format!("http://{addr}/api/models/staged"))
        .bearer_auth(OWNER)
        .json(&body(art.path()))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let st: Value = r.json().await.unwrap();
    assert_eq!(
        st["hash"],
        json!(h),
        "the import's hash, over the exact bytes"
    );
    assert_eq!(st["new"], true);
    assert_eq!(st["kind"], "gbdt");
    assert_eq!(st["imported"], false);
    assert_eq!(st["registry_matches"], true);
    assert!(st["next"].as_str().unwrap().contains("model.import"));
    // Staged, not imported.
    assert!(sm::get(&t.svc.store.pg, &h).await.unwrap().is_none());
    for f in ["manifest.toml", "model.bin", "test_vectors.json"] {
        assert_eq!(
            std::fs::read(staging(&t).join(&h).join(f)).unwrap(),
            std::fs::read(art.path().join(f)).unwrap(),
            "{f}: the exact bytes"
        );
    }

    // An agent sealed to its tools finds it with model.staged...
    let (token, a) = key(&t, "propose").await;
    let list = mcp(
        addr,
        &token,
        "run",
        json!({"action": "model.staged", "args": {}}),
    )
    .await;
    assert_eq!(list["isError"], false, "{list}");
    let x = listed(&list["structuredContent"], &h).expect("listed");
    assert_eq!(x["kind"], "gbdt");
    assert_eq!(x["imported"], false);
    assert_eq!(x["registry_hash"], json!(mb_features::registry::hash_hex()));
    assert!(x["size"].as_u64().unwrap() > 1000);
    assert!(x["staged_at"].is_string() && x["expires_at"].is_string());
    // ... sees how to import it in the action's description ...
    let d = mcp(
        addr,
        &token,
        "describe",
        json!({"kind": "action", "id": "model.import"}),
    )
    .await;
    let about = d["structuredContent"]["about"].as_str().unwrap();
    assert!(
        about.contains("model.staged") && about.contains("staged"),
        "{about}"
    );
    // ... and imports it by a prefix of its hash.
    let r = mcp(
        addr,
        &token,
        "run",
        json!({"action": "model.import", "args": {"staged": &h[..12]}}),
    )
    .await;
    assert_eq!(r["isError"], false, "{r}");
    let out = &r["structuredContent"];
    assert_eq!(out["hash"], json!(h));
    assert_eq!(out["new"], true);
    assert_eq!(out["stage"], "candidate");
    assert_eq!(out["from"], "staging");
    assert_eq!(out["imported_by"], json!(a.who()));
    let row = sm::get(&t.svc.store.pg, &h)
        .await
        .unwrap()
        .expect("registered");
    assert_eq!(row.stage, "candidate");
    assert!(mb_service::models::verify(&t.dir.path().join("models").join(&h)).is_ok());
    // Listed as imported now; through HTTP the same as through MCP.
    let via_http: Value = http
        .get(format!("http://{addr}/api/models/staged"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(listed(&via_http, &h).unwrap()["imported"], true);
    // Importing it again (by HTTP, the CLI's `import --staged`) changes nothing.
    let again: Value = http
        .post(format!("http://{addr}/api/models/import"))
        .bearer_auth(&token)
        .json(&json!({"staged": h}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(again["new"], false, "{again}");
    // Nothing staged under a hash: a clear error naming what to do.
    let e = mcp(
        addr,
        &token,
        "run",
        json!({"action": "model.import", "args": {"staged": "0123456789abcdef"}}),
    )
    .await;
    assert_eq!(e["isError"], true);
    let text = e["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("model.staged") && text.contains("ask the owner"),
        "{text}"
    );
    // Both forms at once are refused.
    let both = t
        .svc
        .run(
            &a,
            "model.import",
            &json!({"staged": h, "manifest_toml": "x", "test_vectors_json": "y"}),
        )
        .await;
    assert!(matches!(both, Err(ServiceError::BadRequest(_))), "{both:?}");
    t.svc
        .model_stage(&Actor::Owner, &h, "retired", "test cleanup")
        .await
        .unwrap();
}

#[tokio::test]
async fn a_file_changed_after_staging_is_refused() {
    let Some(t) = setup().await else { return };
    let art = unique_dir();
    let h = hash_of(art.path());
    let i = ImportIn::from_dir(art.path()).unwrap();
    t.svc.model_stage_artifact(&Actor::Owner, i).await.unwrap();
    // One byte of the weights changes on disk.
    let p = staging(&t).join(&h).join("model.bin");
    let mut b = std::fs::read(&p).unwrap();
    let k = b.len() - 2;
    b[k] ^= 0x01;
    std::fs::write(&p, &b).unwrap();
    let (_, a) = key(&t, "propose").await;
    let e = match t.svc.run(&a, "model.import", &json!({"staged": h})).await {
        Err(ServiceError::BadRequest(e)) => e,
        other => panic!("{other:?}"),
    };
    assert!(e.contains("changed on disk after it was staged"), "{e}");
    assert!(e.contains(&h), "{e}");
    assert!(sm::get(&t.svc.store.pg, &h).await.unwrap().is_none());
    assert!(!t.dir.path().join("models").join(&h).exists());
    // A swapped manifest (same name, other contents) is refused the same way.
    let p = staging(&t).join(&h).join("manifest.toml");
    std::fs::write(&p, std::fs::read_to_string(&p).unwrap() + "\n").unwrap();
    assert!(matches!(
        t.svc.model_import_staged(&a, &h).await,
        Err(ServiceError::BadRequest(_))
    ));
}

#[tokio::test]
async fn only_the_owner_stages_and_the_read_scope_cannot_import() {
    let Some(t) = setup().await else { return };
    let addr = serve(&t).await;
    let art = unique_dir();
    let h = hash_of(art.path());
    let (read_token, read) = key(&t, "read").await;
    let (propose_token, propose) = key(&t, "propose").await;
    let i = ImportIn::from_dir(art.path()).unwrap();
    for who in [&Actor::Public, &read, &propose] {
        assert!(
            matches!(
                t.svc.model_stage_artifact(who, i.clone()).await,
                Err(ServiceError::Scope(_))
            ),
            "{who:?}"
        );
    }
    let http = reqwest::Client::new();
    for token in [None, Some(&read_token), Some(&propose_token)] {
        let mut r = http
            .post(format!("http://{addr}/api/models/staged"))
            .json(&body(art.path()));
        if let Some(tk) = token {
            r = r.bearer_auth(tk);
        }
        assert_eq!(r.send().await.unwrap().status(), 403);
    }
    assert!(!staging(&t).join(&h).exists(), "nothing staged");
    t.svc.model_stage_artifact(&Actor::Owner, i).await.unwrap();
    // Anyone may list; reading can't import, from either path.
    let v = t.svc.run(&read, "model.staged", &json!({})).await.unwrap();
    assert!(listed(&v, &h).is_some());
    for who in [&Actor::Public, &read] {
        assert!(matches!(
            t.svc.run(who, "model.import", &json!({"staged": h})).await,
            Err(ServiceError::Scope(_))
        ));
    }
    let e = mcp(
        addr,
        &read_token,
        "run",
        json!({"action": "model.import", "args": {"staged": h}}),
    )
    .await;
    assert_eq!(e["isError"], true, "{e}");
    assert!(sm::get(&t.svc.store.pg, &h).await.unwrap().is_none());
}

/// Rewrites a staged artifact's record as if it had been staged `days` ago.
fn age(t: &T, h: &str, days: i64) {
    let p = staging(t).join(h).join("staged.json");
    let mut m: Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    m["staged_at"] = json!(chrono::Utc::now() - chrono::Duration::days(days));
    std::fs::write(&p, serde_json::to_vec(&m).unwrap()).unwrap();
}

#[tokio::test]
async fn staged_artifacts_expire_after_seven_days_and_imported_models_stay() {
    let Some(t) = setup().await else { return };
    let (_, a) = key(&t, "propose").await;
    // One imported then aged, one aged without import, one fresh.
    let (x, y, z) = (unique_dir(), unique_dir(), unique_dir());
    let (hx, hy, hz) = (hash_of(x.path()), hash_of(y.path()), hash_of(z.path()));
    for d in [&x, &y, &z] {
        t.svc
            .model_stage_artifact(&Actor::Owner, ImportIn::from_dir(d.path()).unwrap())
            .await
            .unwrap();
    }
    t.svc.model_import_staged(&a, &hx).await.unwrap();
    age(&t, &hx, 8);
    age(&t, &hy, 8);
    age(&t, &hz, 6);
    let v = t.svc.run(&a, "model.staged", &json!({})).await.unwrap();
    assert!(listed(&v, &hx).is_none() && listed(&v, &hy).is_none());
    assert!(listed(&v, &hz).is_some(), "six days old: still here");
    assert!(!staging(&t).join(&hx).exists() && !staging(&t).join(&hy).exists());
    // The imported model is untouched.
    assert!(sm::get(&t.svc.store.pg, &hx).await.unwrap().is_some());
    assert!(mb_service::models::verify(&t.dir.path().join("models").join(&hx)).is_ok());
    // An expired artifact can't be imported.
    assert!(matches!(
        t.svc.model_import_staged(&a, &hy).await,
        Err(ServiceError::NotFound(_))
    ));
    t.svc
        .model_stage(&Actor::Owner, &hx, "retired", "test cleanup")
        .await
        .unwrap();
}

#[tokio::test]
async fn staging_the_same_files_again_changes_nothing() {
    let Some(t) = setup().await else { return };
    let art = unique_dir();
    let h = hash_of(art.path());
    let i = ImportIn::from_dir(art.path()).unwrap();
    let first = t
        .svc
        .model_stage_artifact(&Actor::Owner, i.clone())
        .await
        .unwrap();
    let record = std::fs::read(staging(&t).join(&h).join("staged.json")).unwrap();
    let again = t.svc.model_stage_artifact(&Actor::Owner, i).await.unwrap();
    assert_eq!(first["new"], true);
    assert_eq!(again["new"], false);
    assert_eq!(again["staged_at"], first["staged_at"]);
    assert_eq!(again["hash"], json!(h));
    assert_eq!(
        std::fs::read(staging(&t).join(&h).join("staged.json")).unwrap(),
        record
    );
    let names: Vec<_> = std::fs::read_dir(staging(&t))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(names, vec![h], "one folder, no leftovers");
}
