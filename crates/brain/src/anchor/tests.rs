//! The anchoring job against an in-memory chain and the test database
//! (`MB_TEST_DATABASE_URL`; skipped without one). The tests take turns:
//! batches are global, so each starts by anchoring whatever is waiting.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

use mb_anchor::{Kind, Proof, RecordRef};
use mb_store::exec::JournalRow;

use super::*;

static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Default)]
struct State {
    key: Option<String>,
    balance: u64,
    /// The next confirmations, in order; empty → landed.
    confirms: VecDeque<Outcome>,
    /// What a lookup says per signature: what its confirmation said, or
    /// for one this chain never saw (another run's, expired), not landed.
    chain: HashMap<String, Outcome>,
    refuse: Option<String>,
    /// The signer can't be reached.
    down: bool,
    /// The balance can't be read.
    balance_down: bool,
    /// Block times a later lookup finds (`block_time`), by signature.
    times: HashMap<String, i64>,
    /// Whose balance was read.
    balances: Vec<String>,
    /// A key's own balance, where it isn't `balance`.
    balance_of: HashMap<String, u64>,
    /// The key the signer signs with when it isn't `key` (its key changed
    /// after it answered `pubkey`).
    sign_as: Option<String>,
    /// The key each transaction was signed with.
    signers: Vec<String>,
    signed: Vec<String>,
    sent: Vec<String>,
    lookups: Vec<String>,
    n: u64,
    slot: u64,
}

/// A chain in memory: signs with made-up signatures, lands what it is told.
#[derive(Clone, Default)]
struct FakeChain(Arc<Mutex<State>>);

impl FakeChain {
    fn new() -> Self {
        let c = FakeChain::default();
        {
            let mut s = c.0.lock().unwrap();
            s.key = Some("AnchorKey1111111111111111111111111111111111".into());
            s.balance = 50_000_000;
            s.slot = 1000;
        }
        c
    }
    fn with<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        f(&mut self.0.lock().unwrap())
    }
}

impl AnchorChain for FakeChain {
    async fn pubkey(&self) -> Result<String, ChainError> {
        self.with(|s| {
            if s.down {
                return Err(ChainError::Unavailable("connection refused".into()));
            }
            s.key
                .clone()
                .ok_or_else(|| ChainError::NoKey("no anchor key".into()))
        })
    }
    async fn balance(&self, key: &str) -> anyhow::Result<u64> {
        self.with(|s| {
            s.balances.push(key.to_string());
            if s.balance_down {
                anyhow::bail!("rpc down");
            }
            Ok(s.balance_of.get(key).copied().unwrap_or(s.balance))
        })
    }
    async fn sign(&self, memo: &str) -> Result<Signed, ChainError> {
        self.with(|s| {
            if let Some(r) = &s.refuse {
                return Err(ChainError::Refused(r.clone()));
            }
            // Signed with the key the signer holds now.
            let Some(payer) = s.sign_as.clone().or_else(|| s.key.clone()) else {
                return Err(ChainError::NoKey("no anchor key".into()));
            };
            s.n += 1;
            let sig = format!("sig{}", s.n);
            s.signed.push(memo.to_string());
            s.signers.push(payer.clone());
            Ok(Signed {
                signature: sig,
                valid_until: 100 + s.n,
                tx: memo.as_bytes().to_vec(),
                payer,
            })
        })
    }
    async fn send(&self, tx: &Signed) -> anyhow::Result<()> {
        self.with(|s| s.sent.push(String::from_utf8(tx.tx.clone()).unwrap()));
        Ok(())
    }
    async fn confirm(&self, signature: &str, _valid_until: u64) -> Outcome {
        self.with(|s| {
            s.slot += 1;
            let o = s.confirms.pop_front().unwrap_or(Outcome::Landed {
                slot: s.slot,
                block_time: Some(1_765_000_000),
                err: None,
            });
            s.chain.insert(signature.to_string(), o.clone());
            o
        })
    }
    async fn lookup(&self, signature: &str, _valid_until: u64) -> Outcome {
        self.with(|s| {
            s.lookups.push(signature.to_string());
            s.chain
                .get(signature)
                .cloned()
                .unwrap_or(Outcome::NotLanded)
        })
    }
    async fn block_time(&self, signature: &str, _slot: u64) -> Option<i64> {
        self.with(|s| s.times.get(signature).copied())
    }
}

struct T {
    store: Store,
    status: Arc<RwLock<Status>>,
    _dir: tempfile::TempDir,
}

async fn setup() -> Option<T> {
    let url = std::env::var("MB_TEST_DATABASE_URL").ok()?;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::connect(&url, dir.path()).await.unwrap();
    store.migrate().await.unwrap();
    let t = T {
        store,
        status: Arc::default(),
        _dir: dir,
    };
    // Anchor whatever earlier tests left waiting, so each test starts clean.
    let mut j = t.job(FakeChain::new());
    for _ in 0..20 {
        j.tick().await.unwrap();
        if sa::pending(&t.store.pg, "devnet").await.unwrap().is_none()
            && sa::collect(&t.store.pg, "devnet", 1)
                .await
                .unwrap()
                .is_empty()
        {
            break;
        }
    }
    Some(t)
}

impl T {
    fn job(&self, chain: FakeChain) -> Job<FakeChain> {
        Job::new(chain, self.store.clone(), self.status.clone(), "devnet")
    }
    fn anchor(&self) -> AnchorStatus {
        self.status.read().unwrap().anchor.clone()
    }
}

fn rand_bytes() -> [u8; 32] {
    *blake3::hash(uuid::Uuid::new_v4().as_bytes()).as_bytes()
}

fn rand_hex() -> String {
    mb_anchor::hex(&rand_bytes())
}

/// One record of every kind, created now: (journal refs, the rest).
async fn records(store: &Store) -> Vec<RecordRef> {
    let pg = &store.pg;
    let seq = mb_store::exec::journal_last_seq(pg).await.unwrap() + 1;
    let rows: Vec<JournalRow> = (0..3)
        .map(|k| JournalRow {
            seq: seq + k,
            kind: "kill",
            at: Utc::now(),
            policy: None,
            instrument: None,
            record: json!({"engaged": false, "flatten": false, "by": "anchor-test", "at": 1}),
            raw: Some(format!("frame-{}-{k}", seq).into_bytes()),
        })
        .collect();
    mb_store::exec::insert_journal(pg, &rows).await.unwrap();
    let mut out: Vec<RecordRef> = rows
        .iter()
        .map(|r| RecordRef::new(Kind::Journal, r.seq.to_string()))
        .collect();
    let ph = rand_bytes();
    let name = format!("anchor-test-{}", &rand_hex()[..8]);
    mb_store::exec::put_policy(pg, &name, 1, &ph, &json!({"name": name, "version": 1}))
        .await
        .unwrap();
    out.push(RecordRef::new(Kind::Policy, mb_anchor::hex(&ph)));
    let mh = rand_hex();
    sqlx::query(
        "INSERT INTO models (hash, name, format, stage, manifest, registry_hash, author)
         VALUES ($1, 'anchor-test', 'rules', 'candidate', '{}', $2, 'owner')",
    )
    .bind(&mh)
    .bind(rand_hex())
    .execute(pg)
    .await
    .unwrap();
    out.push(RecordRef::new(Kind::Model, mh));
    let memo: i64 = sqlx::query_scalar(
        "INSERT INTO memos (subject, title, body, grounded, author)
         VALUES ('market', 'anchor test', '{\"sections\": [{\"heading\": \"h\", \"statements\": [{\"text\": \"a 1.50 x\"}]}]}', true, 'agent:anchor-test')
         RETURNING id",
    )
    .fetch_one(pg)
    .await
    .unwrap();
    out.push(RecordRef::new(Kind::Memo, memo.to_string()));
    let prop: i64 = sqlx::query_scalar(
        "INSERT INTO proposals (policy_name, body, author, checks, accepted, memo_id)
         VALUES ($1, '{\"x\": 0.1}', 'agent:anchor-test', '[{\"pass\": true}]', true, $2)
         RETURNING id",
    )
    .bind(&name)
    .bind(memo)
    .fetch_one(pg)
    .await
    .unwrap();
    out.push(RecordRef::new(Kind::Proposal, prop.to_string()));
    out
}

async fn proof_of(store: &Store, r: &RecordRef) -> (Proof, Batch) {
    sa::proof(&store.pg, r, "devnet")
        .await
        .unwrap()
        .unwrap_or_else(|| panic!("{r} is in no batch"))
}

/// Every record is in exactly one batch, and their leaves lead to its
/// root.
async fn each_once(store: &Store, recs: &[RecordRef]) -> Vec<i64> {
    let mut batches = vec![];
    for r in recs {
        let n: i64 =
            sqlx::query_scalar("SELECT count(*) FROM anchor_leaves WHERE kind = $1 AND ref = $2")
                .bind(r.kind.as_str())
                .bind(&r.reference)
                .fetch_one(&store.pg)
                .await
                .unwrap();
        assert_eq!(n, 1, "{r} is in {n} batches");
        let (p, b) = proof_of(store, r).await;
        assert_eq!(p.check(), Ok(()), "{r}");
        batches.push(b.id);
    }
    batches
}

#[tokio::test]
async fn a_batch_lands_and_every_kind_of_record_proves() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let recs = records(&t.store).await;
    let chain = FakeChain::new();
    let mut j = t.job(chain.clone());
    j.tick().await.unwrap();
    let batches = each_once(&t.store, &recs).await;
    assert!(
        batches.windows(2).all(|w| w[0] == w[1]),
        "one batch: {batches:?}"
    );
    let (p, b) = proof_of(&t.store, &recs[0]).await;
    assert_eq!(b.state, "landed");
    assert_eq!(b.network, "devnet");
    assert_eq!(b.attempts, 1);
    assert_eq!(chain.with(|s| s.sent.clone()), vec![b.memo.clone()]);
    let landing = p.landing.clone().expect("landed proof");
    assert_eq!(Some(landing.signature.as_str()), b.signature.as_deref());
    assert_eq!(landing.block_time, Some(1_765_000_000));
    assert_eq!(
        p.anchor_key.as_deref(),
        Some("AnchorKey1111111111111111111111111111111111")
    );
    // Every kind proves, against the chain too.
    for r in &recs {
        let (p, _) = proof_of(&t.store, r).await;
        let tx = mb_anchor::ChainTx {
            memos: vec![p.memo.clone()],
            succeeded: true,
            signers: vec![p.anchor_key.clone().unwrap()],
            slot: Some(b.slot.unwrap() as u64),
            block_time: Some(1_765_000_000),
        };
        assert_eq!(p.check_chain(&tx), Ok(()), "{r}");
    }
    // Order: journal by seq first, then policy, model, memo, proposal.
    let mut positions = vec![];
    for r in &recs {
        positions.push(proof_of(&t.store, r).await.0.index);
    }
    assert!(positions.windows(2).all(|w| w[0] < w[1]), "{positions:?}");
    let a = t.anchor();
    assert_eq!(a.state, "waiting", "{a:?}");
    assert_eq!(a.last_batch, Some(b.id));
    assert_eq!(a.balance_lamports, Some(50_000_000));
    assert_eq!(a.network, "devnet");
    assert!(a.last_landed_at.is_some());
    // Nothing new: nothing sent.
    j.tick().await.unwrap();
    assert_eq!(chain.with(|s| s.sent.len()), 1);
    assert_eq!(t.anchor().detail, "nothing new to anchor");
}

#[tokio::test]
async fn not_landed_is_sent_again_with_the_same_leaves() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let recs = records(&t.store).await;
    let chain = FakeChain::new();
    chain.with(|s| s.confirms.push_back(Outcome::NotLanded));
    let mut j = t.job(chain.clone());
    j.tick().await.unwrap();
    let (_, b1) = proof_of(&t.store, &recs[0]).await;
    assert_eq!((b1.state.as_str(), b1.attempts), ("pending", 1));
    assert_eq!(b1.signature.as_deref(), Some("sig1"));
    assert!(
        t.anchor().detail.contains("sending it again"),
        "{:?}",
        t.anchor()
    );
    let leaves_before = sa::batch_leaves(&t.store.pg, b1.id).await.unwrap();
    // Records written meanwhile wait for the next batch.
    let later = records(&t.store).await;
    j.tick().await.unwrap();
    let (_, b2) = proof_of(&t.store, &recs[0]).await;
    assert_eq!(b2.id, b1.id);
    assert_eq!((b2.state.as_str(), b2.attempts), ("landed", 2));
    assert_eq!(b2.signature.as_deref(), Some("sig2"), "a fresh transaction");
    assert_eq!(b2.root, b1.root);
    assert_eq!(
        sa::batch_leaves(&t.store.pg, b1.id).await.unwrap(),
        leaves_before
    );
    // The same memo both times, then the next batch's.
    let sent = chain.with(|s| s.sent.clone());
    assert_eq!(sent[0], sent[1]);
    assert_eq!(sent[0], b1.memo);
    each_once(&t.store, &recs).await;
    let next = each_once(&t.store, &later).await;
    assert!(next.iter().all(|id| *id > b1.id));
}

#[tokio::test]
async fn unknown_at_restart_is_reconciled_by_signature() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let recs = records(&t.store).await;
    let chain = FakeChain::new();
    chain.with(|s| s.confirms.push_back(Outcome::Unknown));
    let mut j = t.job(chain.clone());
    j.tick().await.unwrap();
    let (_, b) = proof_of(&t.store, &recs[0]).await;
    assert_eq!(b.state, "pending");
    assert_eq!(b.signature.as_deref(), Some("sig1"));
    // Still unknown on the next run: it waits, sends nothing.
    j.tick().await.unwrap();
    assert_eq!(chain.with(|s| s.sent.len()), 1);
    assert_eq!(t.anchor().state, "running");
    drop(j);
    // Restart: the chain has it now.
    chain.with(|s| {
        s.chain.insert(
            "sig1".into(),
            Outcome::Landed {
                slot: 4242,
                block_time: Some(1_765_000_100),
                err: None,
            },
        )
    });
    let mut j = t.job(chain.clone());
    j.tick().await.unwrap();
    let (p, b) = proof_of(&t.store, &recs[0]).await;
    assert_eq!(
        (b.state.as_str(), b.slot, b.attempts),
        ("landed", Some(4242), 1)
    );
    assert_eq!(p.landing.unwrap().signature, "sig1");
    assert_eq!(chain.with(|s| s.signed.len()), 1, "never signed twice");
    assert!(chain.with(|s| s.lookups.contains(&"sig1".to_string())));
}

#[tokio::test]
async fn a_refusal_pauses_and_says_so_then_lands() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let recs = records(&t.store).await;
    let chain = FakeChain::new();
    let why = "anchor cap reached: 300 transactions in the last 24 hours";
    chain.with(|s| s.refuse = Some(why.into()));
    let mut j = t.job(chain.clone());
    j.tick().await.unwrap();
    let a = t.anchor();
    assert_eq!(a.state, "paused");
    assert_eq!(a.detail, format!("paused: {why}"));
    assert!(a.pending_leaves >= recs.len() as u64);
    let (_, b) = proof_of(&t.store, &recs[0]).await;
    assert_eq!((b.state.as_str(), b.attempts), ("pending", 0));
    assert!(b.last_error.unwrap().contains("cap reached"));
    assert!(chain.with(|s| s.sent.is_empty()));
    chain.with(|s| s.refuse = None);
    j.tick().await.unwrap();
    let (_, b2) = proof_of(&t.store, &recs[0]).await;
    assert_eq!((b2.id, b2.state.as_str()), (b.id, "landed"));
    assert_eq!(t.anchor().state, "waiting");
}

#[tokio::test]
async fn a_restart_mid_batch_loses_and_repeats_nothing() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let recs = records(&t.store).await;
    // The process stopped right after writing the batch, before signing.
    let leaves = sa::collect(&t.store.pg, "devnet", MAX_LEAVES)
        .await
        .unwrap();
    let b = sa::create_batch(&t.store.pg, &leaves, "devnet", None)
        .await
        .unwrap();
    // A record can't go into a second batch.
    assert!(
        sa::create_batch(&t.store.pg, &leaves[..1], "devnet", None)
            .await
            .is_err()
    );
    // Written after the crash.
    let later = records(&t.store).await;
    let chain = FakeChain::new();
    let mut j = t.job(chain.clone());
    j.tick().await.unwrap();
    let (_, b1) = proof_of(&t.store, &recs[0]).await;
    assert_eq!((b1.id, b1.state.as_str()), (b.id, "landed"));
    assert_eq!(b1.count as usize, leaves.len());
    // The anchor key it was sent with is recorded.
    assert!(b1.anchor_key.is_some());
    each_once(&t.store, &recs).await;
    let ids = each_once(&t.store, &later).await;
    assert!(
        ids.iter().all(|i| *i > b.id),
        "the later records in a later batch"
    );
    // No journal row with bytes was skipped between the two (from this
    // test's first record on: other test binaries batch by hand).
    let gaps: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM journal j WHERE j.seq >= $1 AND j.raw IS NOT NULL AND NOT EXISTS
           (SELECT 1 FROM anchor_leaves l WHERE l.kind = 'journal' AND l.ref = j.seq::text)",
    )
    .bind(recs[0].reference.parse::<i64>().unwrap())
    .fetch_one(&t.store.pg)
    .await
    .unwrap();
    assert_eq!(gaps, 0);
}

#[tokio::test]
async fn without_an_anchor_key_the_job_is_off_and_sends_nothing() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let _ = records(&t.store).await;
    let chain = FakeChain::new();
    chain.with(|s| s.key = None);
    let mut j = t.job(chain.clone());
    j.tick().await.unwrap();
    let a = t.anchor();
    assert_eq!(a.state, "off");
    assert!(a.detail.contains("no anchor key"), "{}", a.detail);
    assert!(sa::pending(&t.store.pg, "devnet").await.unwrap().is_none());
    // The key appears: the next run anchors.
    chain.with(|s| s.key = Some("K".into()));
    j.tick().await.unwrap();
    assert_eq!(t.anchor().anchor_key.as_deref(), Some("K"));
    assert_eq!(chain.with(|s| s.sent.len()), 1);
}

#[tokio::test]
async fn a_low_balance_puts_an_item_on_the_agenda() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let chain = FakeChain::new();
    let key = format!("LowKey{}", &rand_hex()[..10]);
    chain.with(|s| {
        s.key = Some(key.clone());
        s.balance = 1_000_000;
    });
    let mut j = t.job(chain);
    j.tick().await.unwrap();
    assert_eq!(t.anchor().balance_lamports, Some(1_000_000));
    let items = mb_store::mind::agenda_list(&t.store.pg, Some("open"), 500)
        .await
        .unwrap();
    let it = items
        .iter()
        .find(|i| i.subject == format!("anchor:{key}"))
        .expect("an agenda item");
    assert_eq!(it.kind, "anchor_balance_low");
    assert!(it.reason.contains("0.001000 SOL"), "{}", it.reason);
}

#[tokio::test]
async fn an_unreachable_signer_is_failing_not_off_and_counts_still_show() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let recs = records(&t.store).await;
    let chain = FakeChain::new();
    chain.with(|s| s.down = true);
    let mut j = t.job(chain.clone());
    j.tick().await.unwrap();
    let a = t.anchor();
    assert_eq!(a.state, "failing", "{a:?}");
    assert!(a.detail.contains("couldn't ask the signer"), "{}", a.detail);
    assert!(a.detail.contains("connection refused"), "{}", a.detail);
    assert!(
        a.pending_leaves >= recs.len() as u64,
        "the waiting records are counted: {a:?}"
    );
    assert!(chain.with(|s| s.sent.is_empty()));
    // Back: the next run anchors.
    chain.with(|s| s.down = false);
    j.tick().await.unwrap();
    assert_eq!(t.anchor().state, "waiting");
    assert_eq!(proof_of(&t.store, &recs[0]).await.1.state, "landed");
}

#[tokio::test]
async fn a_new_anchor_key_is_followed_and_recorded() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let chain = FakeChain::new();
    let old = chain.with(|s| s.key.clone().unwrap());
    let mut j = t.job(chain.clone());
    let first = records(&t.store).await;
    j.tick().await.unwrap();
    assert_eq!(
        proof_of(&t.store, &first[0]).await.1.anchor_key.as_deref(),
        Some(old.as_str())
    );
    // The signer's anchor key changes; the job's cached key is the old one.
    let new = format!("NewKey{}", &rand_hex()[..10]);
    chain.with(|s| s.key = Some(new.clone()));
    let recs = records(&t.store).await;
    j.tick().await.unwrap();
    let (p, b) = proof_of(&t.store, &recs[0]).await;
    assert_eq!(b.state, "landed");
    assert_eq!(chain.with(|s| s.signers.last().cloned()), Some(new.clone()));
    assert_eq!(
        b.anchor_key.as_deref(),
        Some(new.as_str()),
        "the key that signed"
    );
    assert_eq!(p.anchor_key.as_deref(), Some(new.as_str()));
    let tx = mb_anchor::ChainTx {
        memos: vec![p.memo.clone()],
        succeeded: true,
        signers: vec![new.clone()],
        slot: b.slot.map(|s| s as u64),
        block_time: Some(1_765_000_000),
    };
    assert_eq!(p.check_chain(&tx), Ok(()));
    assert_eq!(t.anchor().anchor_key.as_deref(), Some(new.as_str()));
    assert_eq!(
        chain.with(|s| s.balances.last().cloned()),
        Some(new.clone()),
        "the new key's balance is watched"
    );
    // The next batch is written with the new key from the start.
    let more = records(&t.store).await;
    j.tick().await.unwrap();
    assert_eq!(
        proof_of(&t.store, &more[0]).await.1.anchor_key.as_deref(),
        Some(new.as_str())
    );
    assert_eq!(chain.with(|s| s.balances.last().cloned()), Some(new));
}

#[tokio::test]
async fn another_networks_pending_batch_is_never_sent_here() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let recs = records(&t.store).await;
    // Written on devnet and never sent (the brain was switched to mainnet).
    let leaves = sa::collect(&t.store.pg, "devnet", MAX_LEAVES)
        .await
        .unwrap();
    let dev = sa::create_batch(&t.store.pg, &leaves, "devnet", Some("DevKey"))
        .await
        .unwrap();
    let chain = FakeChain::new();
    let mut j = Job::new(chain.clone(), t.store.clone(), t.status.clone(), "mainnet");
    // The mainnet job anchors everything not yet on mainnet, a few batches
    // a run (the test database's whole history the first time).
    for _ in 0..20 {
        j.tick().await.unwrap();
        if sa::pending(&t.store.pg, "mainnet").await.unwrap().is_none()
            && sa::collect(&t.store.pg, "mainnet", 1)
                .await
                .unwrap()
                .is_empty()
        {
            break;
        }
    }
    // The devnet batch is untouched: never signed, sent or looked up here.
    let d = sa::batch(&t.store.pg, dev.id).await.unwrap().unwrap();
    assert_eq!(
        (d.state.as_str(), d.attempts, d.signature.clone()),
        ("pending", 0, None)
    );
    assert!(!chain.with(|s| s.sent.contains(&dev.memo)));
    assert!(!chain.with(|s| s.signed.contains(&dev.memo)));
    // The same records have their own batch on mainnet, landed, and each
    // record proves from it (a landed batch on the preferred network).
    for r in &recs {
        let (p, b) = sa::proof(&t.store.pg, r, "mainnet").await.unwrap().unwrap();
        assert_eq!(
            (b.network.as_str(), b.state.as_str()),
            ("mainnet", "landed")
        );
        assert_ne!(b.id, dev.id);
        assert_eq!(p.network, "mainnet");
        assert_eq!(p.check(), Ok(()), "{r}");
        let n: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM anchor_leaves WHERE kind = $1 AND ref = $2 AND network = 'mainnet'",
        )
        .bind(r.kind.as_str())
        .bind(&r.reference)
        .fetch_one(&t.store.pg)
        .await
        .unwrap();
        assert_eq!(n, 1, "{r}: once on mainnet");
        // Preferring devnet, a landed batch still wins over the pending one.
        let (_, b) = sa::proof(&t.store.pg, r, "devnet").await.unwrap().unwrap();
        assert_eq!(b.network, "mainnet");
    }
    assert_eq!(t.anchor().network, "mainnet");
    // A devnet job sends its own batch, and the record then proves from
    // devnet when devnet is preferred.
    let mut d = t.job(FakeChain::new());
    d.tick().await.unwrap();
    let d = sa::batch(&t.store.pg, dev.id).await.unwrap().unwrap();
    assert_eq!(d.state, "landed");
    let (_, b) = sa::proof(&t.store.pg, &recs[0], "devnet")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(b.id, dev.id);
}

#[tokio::test]
async fn a_block_time_the_node_didnt_know_is_filled_in_later() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let recs = records(&t.store).await;
    let chain = FakeChain::new();
    chain.with(|s| {
        s.confirms.push_back(Outcome::Landed {
            slot: 5151,
            block_time: None,
            err: None,
        })
    });
    let mut j = t.job(chain.clone());
    j.tick().await.unwrap();
    let (p, b) = proof_of(&t.store, &recs[0]).await;
    assert_eq!((b.state.as_str(), b.block_time), ("landed", None));
    assert_eq!(p.landing.unwrap().block_time, None);
    // Still unknown on the next run: nothing changes.
    j.tick().await.unwrap();
    assert_eq!(proof_of(&t.store, &recs[0]).await.1.block_time, None);
    // The node knows it now.
    let sig = b.signature.clone().unwrap();
    chain.with(|s| s.times.insert(sig.clone(), 1_765_000_555));
    j.tick().await.unwrap();
    let (p, b) = proof_of(&t.store, &recs[0]).await;
    assert_eq!(b.block_time.map(|t| t.timestamp()), Some(1_765_000_555));
    assert_eq!(p.landing.unwrap().block_time, Some(1_765_000_555));
    // Filled in once: it can't change after, nor can the slot.
    assert!(
        !sa::fill_block_time(&t.store.pg, b.id, Utc::now())
            .await
            .unwrap()
    );
    for sql in [
        "UPDATE anchor_batches SET block_time = now() WHERE id = $1",
        "UPDATE anchor_batches SET block_time = NULL WHERE id = $1",
        "UPDATE anchor_batches SET slot = 1 WHERE id = $1",
    ] {
        assert!(
            sqlx::query(sql)
                .bind(b.id)
                .execute(&t.store.pg)
                .await
                .is_err(),
            "{sql}"
        );
    }
}

/// `RpcChain`'s block time: `getTransaction` asked a few times, then
/// `getBlockTime(slot)` when the node hasn't indexed the transaction.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_rpc_chain_reads_the_block_time_or_falls_back_to_the_slot() {
    let node = mb_fakes::FakeSolana::start();
    let rpc = mb_chain::ChainRpc::new(&node.url, None);
    let dir = tempfile::tempdir().unwrap();
    let mut chain = RpcChain::new(
        rpc,
        mb_chain::SocketSigner::new(dir.path().join("none.sock")),
        1_000,
    );
    chain.poll = Duration::from_millis(5);
    let sig = bs58::encode([9u8; 64]).into_string();
    // Not indexed, no block time: None, after asking getTransaction a few
    // times and getBlockTime once.
    assert_eq!(chain.block_time(&sig, 77).await, None);
    assert_eq!(node.calls("getTransaction").len(), BLOCK_TIME_TRIES);
    assert_eq!(node.calls("getBlockTime"), vec![json!([77])]);
    // The slot's block time.
    node.set_block_time(77, 1_765_123_456);
    assert_eq!(chain.block_time(&sig, 77).await, Some(1_765_123_456));
    // Indexed: from the transaction, without getBlockTime.
    let before = node.calls("getBlockTime").len();
    node.set_transaction(
        &sig,
        json!({"slot": 77, "blockTime": 1_765_000_001, "meta": {"err": null},
               "transaction": {"message": {"header": {"numRequiredSignatures": 1},
                   "accountKeys": ["11111111111111111111111111111111"], "instructions": []}}}),
    );
    assert_eq!(chain.block_time(&sig, 77).await, Some(1_765_000_001));
    assert_eq!(node.calls("getBlockTime").len(), before);
    // An unusable signature: None, nothing asked.
    assert_eq!(chain.block_time("not base58 0OIl", 77).await, None);
}

/// A real `mb-signer` with an anchor key, serving a socket on a thread of
/// its own (as in `crates/chain/tests/anchor.rs`): (socket, anchor key).
fn signer_with_anchor_key(dir: &std::path::Path) -> (std::path::PathBuf, String) {
    use mb_signer::key::SessionKey;
    use mb_signer::policy::AnchorLimits;
    use mb_swig::mandate::{Mandate, Mode};
    let mut m = Mandate::c2_default();
    m.mode = Mode::Direct;
    let journal = mb_signer::Journal::open(&dir.join("j.jsonl")).unwrap();
    let k = SessionKey::generate();
    let key = k.pubkey().to_string();
    let s = mb_signer::Signer::new(SessionKey::generate(), m, journal)
        .unwrap()
        .with_anchor(k, AnchorLimits::default())
        .unwrap();
    let path = dir.join("signer.sock");
    let (s, p) = (Arc::new(s), path.clone());
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let _ = rt.block_on(mb_signer::server::serve(s, &p));
    });
    let t0 = std::time::Instant::now();
    while !path.exists() {
        assert!(t0.elapsed() < Duration::from_secs(10), "no signer socket");
        std::thread::sleep(Duration::from_millis(10));
    }
    (path, key)
}

/// The real chain side: `RpcChain` with a real signer holding an anchor
/// key and the fake node (sent transactions land and read back with their
/// memo). One batch goes from written to landed, and every record's proof
/// checks against the transaction as the node returns it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_real_chain_side_lands_a_batch_that_verifies_on_chain() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let dir = tempfile::tempdir().unwrap();
    let (sock, key) = signer_with_anchor_key(dir.path());
    let node = mb_fakes::FakeSolana::start();
    node.set_auto_land(true);
    node.set_account_lamports(&key, "11111111111111111111111111111111", vec![], 20_000_000);
    let rpc = mb_chain::ChainRpc::new(&node.url, None);
    let mut chain = RpcChain::new(rpc.clone(), mb_chain::SocketSigner::new(&sock), 1_000);
    chain.confirm_wait = Duration::from_secs(5);
    chain.poll = Duration::from_millis(10);
    let recs = records(&t.store).await;
    let mut j = Job::new(chain, t.store.clone(), t.status.clone(), "localnet");
    j.tick().await.unwrap();
    let a = t.anchor();
    assert_eq!(a.state, "waiting", "{a:?}");
    assert_eq!(a.anchor_key.as_deref(), Some(key.as_str()));
    assert_eq!(a.balance_lamports, Some(20_000_000));
    assert_eq!(node.sent().len(), 1, "one transaction for the batch");
    let batches = each_once(&t.store, &recs).await;
    assert!(batches.windows(2).all(|w| w[0] == w[1]));
    for r in &recs {
        let (p, b) = proof_of(&t.store, r).await;
        assert_eq!(b.state, "landed");
        assert_eq!(b.anchor_key.as_deref(), Some(key.as_str()));
        let l = p.landing.clone().expect("landed");
        assert!(l.block_time.is_some(), "the block time from the node");
        let sig: mb_chain::Signature = l.signature.parse().unwrap();
        let tx = rpc
            .transaction_memos(&sig)
            .await
            .unwrap()
            .expect("the node has it");
        assert_eq!(tx.slot, l.slot);
        assert_eq!(p.check_chain(&tx.chain_tx()), Ok(()), "{r}");
    }
}

/// The twin: the same, against Surfpool (offline, from the fixtures), so
/// the Memo transaction really executes. Needs Surfpool (see CLAUDE.md):
/// `cargo test -p mb-brain the_twin_lands -- --ignored`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn the_twin_lands_an_anchor_that_verifies_on_chain() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let v = mb_twin::validator::Validator::start(mb_twin::validator::Source::Fixtures)
        .await
        .expect("surfpool");
    let dir = tempfile::tempdir().unwrap();
    let (sock, key) = signer_with_anchor_key(dir.path());
    let rpc = mb_chain::ChainRpc::new(&v.rpc_url, None);
    rpc.call(
        "surfnet_setAccount",
        json!([key, {"lamports": 1_000_000_000u64, "data": "",
                     "owner": "11111111111111111111111111111111", "executable": false}]),
    )
    .await
    .expect("fund the anchor key");
    let mut chain = RpcChain::new(rpc.clone(), mb_chain::SocketSigner::new(&sock), 1_000);
    chain.confirm_wait = Duration::from_secs(30);
    chain.poll = Duration::from_millis(200);
    let recs = records(&t.store).await;
    let mut j = Job::new(chain, t.store.clone(), t.status.clone(), "localnet");
    j.tick().await.unwrap();
    let a = t.anchor();
    let (p, b) = proof_of(&t.store, &recs[0]).await;
    assert_eq!(b.state, "landed", "{a:?}; {}", v.log_tail(30));
    let sig: mb_chain::Signature = p.landing.clone().unwrap().signature.parse().unwrap();
    let tx = rpc
        .transaction_memos(&sig)
        .await
        .unwrap()
        .expect("surfpool has it");
    assert!(tx.succeeded, "the Memo program ran");
    for r in &recs {
        let (p, _) = proof_of(&t.store, r).await;
        assert_eq!(p.check_chain(&tx.chain_tx()), Ok(()), "{r}");
    }
    v.stop().await;
}

// The community edition's flags.
mod community;

/// A real-looking anchor key (base58 of 32 bytes), as a pin must be.
fn real_key(b: u8) -> String {
    mb_chain::Address::new_from_array([b; 32]).to_string()
}

/// PoF Phase 0: with a pin, only that key anchors. The signer's key is
/// checked before anything is written, and the key that actually signed
/// before anything is recorded or sent; a pin that isn't an address
/// refuses everything. Each refusal is `off` with the reason, and the next
/// run anchors once the keys match.
#[tokio::test]
async fn only_the_pinned_key_anchors() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let (pinned, other) = (real_key(41), real_key(42));
    let recs = records(&t.store).await;
    let chain = FakeChain::new();
    chain.with(|s| s.key = Some(other.clone()));
    let mut j = t.job(chain.clone()).pinned(Some(format!(" {pinned} ")));
    assert_eq!(t.anchor().pinned_key.as_deref(), Some(pinned.as_str()));
    j.tick().await.unwrap();
    let a = t.anchor();
    assert_eq!(a.state, "off", "{a:?}");
    assert!(a.detail.contains("isn't the pinned key"), "{}", a.detail);
    assert!(a.detail.contains(&other) && a.detail.contains(&pinned));
    assert_eq!(
        a.anchor_key, None,
        "a key that isn't the pin isn't shown as the one in use"
    );
    assert!(sa::pending(&t.store.pg, "devnet").await.unwrap().is_none());
    assert!(chain.with(|s| s.signed.is_empty() && s.sent.is_empty()));
    assert!(
        a.pending_leaves >= recs.len() as u64,
        "the waiting records still show"
    );
    // The signer gets the pinned key: anchored.
    chain.with(|s| s.key = Some(pinned.clone()));
    j.tick().await.unwrap();
    let (_, b) = proof_of(&t.store, &recs[0]).await;
    assert_eq!(b.state, "landed");
    assert_eq!(b.anchor_key.as_deref(), Some(pinned.as_str()));
    assert_eq!(t.anchor().state, "waiting");
    // The key changes under the job between the check and the signature:
    // the transaction it signed is never recorded or sent.
    let more = records(&t.store).await;
    chain.with(|s| s.sign_as = Some(other.clone()));
    j.tick().await.unwrap();
    let a = t.anchor();
    assert_eq!(a.state, "off", "{a:?}");
    assert!(a.detail.contains("isn't the pinned key"), "{}", a.detail);
    let pending = sa::pending(&t.store.pg, "devnet")
        .await
        .unwrap()
        .expect("its batch waits");
    assert_eq!(pending.signature, None, "nothing recorded as sent");
    assert_eq!(pending.attempts, 0);
    assert!(pending.last_error.unwrap().contains("isn't the pinned key"));
    assert_eq!(
        chain.with(|s| s.sent.len()),
        1,
        "only the first batch was sent"
    );
    chain.with(|s| s.sign_as = None);
    j.tick().await.unwrap();
    assert_eq!(proof_of(&t.store, &more[0]).await.1.state, "landed");
    // A key that changed between runs is caught before anything is
    // written: asked every run.
    let later = records(&t.store).await;
    chain.with(|s| s.key = Some(other.clone()));
    j.tick().await.unwrap();
    assert_eq!(t.anchor().state, "off");
    assert!(sa::pending(&t.store.pg, "devnet").await.unwrap().is_none());
    chain.with(|s| s.key = Some(pinned.clone()));
    j.tick().await.unwrap();
    assert_eq!(proof_of(&t.store, &later[0]).await.1.state, "landed");
    // A pin that isn't a Solana address refuses whatever the signer holds.
    let mut bad = t.job(chain.clone()).pinned(Some("not-a-key".into()));
    let _ = records(&t.store).await;
    bad.tick().await.unwrap();
    let a = t.anchor();
    assert_eq!(a.state, "off");
    assert!(a.detail.contains("isn't a Solana address"), "{}", a.detail);
    assert_eq!(chain.with(|s| s.sent.len()), 3, "nothing more sent");
}

/// PoF Phase 0: under the floor (or with the balance unread) no batch is
/// written or sent, said in status as `paused`; funded, the next run
/// anchors. The low-balance item comes at twice the floor.
#[tokio::test]
async fn under_the_floor_nothing_is_written_or_sent() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let recs = records(&t.store).await;
    let chain = FakeChain::new();
    let key = real_key(43);
    chain.with(|s| {
        s.key = Some(key.clone());
        s.balance = 9_999_999;
    });
    let mut j = t.job(chain.clone()).floor(10_000_000);
    assert_eq!(t.anchor().floor_lamports, 10_000_000);
    j.tick().await.unwrap();
    let a = t.anchor();
    assert_eq!(a.state, "paused", "{a:?}");
    assert!(
        a.detail.contains("under the floor of 0.010000000 SOL"),
        "{}",
        a.detail
    );
    assert!(a.detail.contains("holds 0.009999999 SOL"), "{}", a.detail);
    assert_eq!(a.balance_lamports, Some(9_999_999));
    assert!(sa::pending(&t.store.pg, "devnet").await.unwrap().is_none());
    assert!(chain.with(|s| s.signed.is_empty()));
    let items = mb_store::mind::agenda_list(&t.store.pg, Some("open"), 500)
        .await
        .unwrap();
    let it = items
        .iter()
        .find(|i| i.subject == format!("anchor:{key}"))
        .expect("an agenda item");
    assert!(it.reason.contains("under 0.020"), "{}", it.reason);
    // The balance can't be read: still nothing written or sent.
    chain.with(|s| {
        s.balance = 250_000_000;
        s.balance_down = true;
    });
    j.tick().await.unwrap();
    let a = t.anchor();
    assert_eq!(a.state, "paused", "{a:?}");
    assert!(a.detail.contains("couldn't be read"), "{}", a.detail);
    assert!(sa::pending(&t.store.pg, "devnet").await.unwrap().is_none());
    // Funded and readable: anchored on the next run.
    chain.with(|s| s.balance_down = false);
    j.tick().await.unwrap();
    assert_eq!(t.anchor().state, "waiting");
    assert_eq!(proof_of(&t.store, &recs[0]).await.1.state, "landed");
}

/// Review F13: the signer is asked for its key every run, before the
/// balance is checked: a new key under the floor signs and sends nothing,
/// though the key it held before was funded.
#[tokio::test]
async fn the_floor_is_checked_against_the_key_the_signer_holds_now() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let (old, new) = (real_key(44), real_key(45));
    let chain = FakeChain::new();
    chain.with(|s| {
        s.key = Some(old.clone());
        s.balance_of.insert(new.clone(), 1_000);
    });
    let mut j = t.job(chain.clone()).floor(10_000_000);
    let first = records(&t.store).await;
    j.tick().await.unwrap();
    assert_eq!(proof_of(&t.store, &first[0]).await.1.state, "landed");
    let (signed, sent) = chain.with(|s| (s.signed.len(), s.sent.len()));
    // The signer now holds a key with almost nothing in it.
    chain.with(|s| s.key = Some(new.clone()));
    let _more = records(&t.store).await;
    j.tick().await.unwrap();
    let a = t.anchor();
    assert_eq!(a.state, "paused", "{a:?}");
    assert!(a.detail.contains(&new), "{}", a.detail);
    assert_eq!(a.anchor_key.as_deref(), Some(new.as_str()));
    assert_eq!(a.balance_lamports, Some(1_000));
    assert_eq!(
        chain.with(|s| (s.signed.len(), s.sent.len())),
        (signed, sent),
        "nothing signed or sent from the unfunded key"
    );
    assert!(sa::pending(&t.store.pg, "devnet").await.unwrap().is_none());
    assert_eq!(chain.with(|s| s.balances.last().cloned()), Some(new));
}

/// Review F4: under the floor, or with the pin refusing, nothing is
/// written, signed or sent, but a batch already sent is still looked up
/// (and recorded once it landed), and missing block times are still
/// filled in.
#[tokio::test]
async fn a_refusal_stops_sending_but_not_confirming_or_backfilling() {
    let _turn = TURN.lock().await;
    let Some(t) = setup().await else {
        return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
    };
    let key = real_key(46);
    let chain = FakeChain::new();
    chain.with(|s| s.key = Some(key.clone()));
    let mut j = t
        .job(chain.clone())
        .floor(10_000_000)
        .pinned(Some(key.clone()));
    // Batch 1 lands; the node doesn't know its block time yet.
    chain.with(|s| {
        s.confirms.push_back(Outcome::Landed {
            slot: 5_000,
            block_time: None,
            err: None,
        })
    });
    let first = records(&t.store).await;
    j.tick().await.unwrap();
    let b1 = proof_of(&t.store, &first[0]).await.1;
    assert_eq!((b1.state.as_str(), b1.block_time), ("landed", None));
    // Batch 2 is sent; not confirmed yet.
    chain.with(|s| s.confirms.push_back(Outcome::Unknown));
    let second = records(&t.store).await;
    j.tick().await.unwrap();
    let b2 = proof_of(&t.store, &second[0]).await.1;
    assert_eq!(b2.state, "pending");
    let sig2 = b2.signature.clone().expect("sent");
    // Meanwhile batch 2 lands, the node learns batch 1's time, and the
    // wallet drops under the floor.
    let sig1 = b1.signature.clone().unwrap();
    chain.with(|s| {
        s.chain.insert(
            sig2.clone(),
            Outcome::Landed {
                slot: 5_001,
                block_time: Some(1_765_000_100),
                err: None,
            },
        );
        s.times.insert(sig1, 1_765_000_050);
        s.balance = 1_000;
    });
    let signed = chain.with(|s| s.signed.len());
    let third = records(&t.store).await;
    j.tick().await.unwrap();
    let a = t.anchor();
    assert_eq!(a.state, "paused", "{a:?}");
    let b2 = proof_of(&t.store, &second[0]).await.1;
    assert_eq!(b2.state, "landed", "looked up and recorded while paused");
    assert_eq!(b2.block_time.map(|x| x.timestamp()), Some(1_765_000_100));
    let b1 = sa::batch(&t.store.pg, b1.id).await.unwrap().unwrap();
    assert_eq!(
        b1.block_time.map(|x| x.timestamp()),
        Some(1_765_000_050),
        "filled in while paused"
    );
    assert_eq!(chain.with(|s| s.signed.len()), signed, "nothing signed");
    assert!(
        sa::proof(&t.store.pg, &third[0], "devnet")
            .await
            .unwrap()
            .is_none(),
        "nothing new written"
    );
    // Funded: batch 3 is sent, not confirmed yet; then the signer's key
    // changes and the pin refuses. Batch 3 is still looked up.
    chain.with(|s| {
        s.balance = 50_000_000;
        s.confirms.push_back(Outcome::Unknown);
    });
    j.tick().await.unwrap();
    let b3 = proof_of(&t.store, &third[0]).await.1;
    assert_eq!(b3.state, "pending");
    chain.with(|s| {
        s.chain.insert(
            b3.signature.clone().unwrap(),
            Outcome::Landed {
                slot: 5_002,
                block_time: Some(1_765_000_200),
                err: None,
            },
        );
        s.key = Some(real_key(47));
    });
    let signed = chain.with(|s| s.signed.len());
    let _fourth = records(&t.store).await;
    j.tick().await.unwrap();
    let a = t.anchor();
    assert_eq!(a.state, "off", "{a:?}");
    assert!(a.detail.contains("isn't the pinned key"), "{}", a.detail);
    assert_eq!(proof_of(&t.store, &third[0]).await.1.state, "landed");
    assert_eq!(chain.with(|s| s.signed.len()), signed, "nothing signed");
}
