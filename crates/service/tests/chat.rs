//! The built-in chat end to end: the real service and database against the
//! fake Claude Messages API (`mb_fakes::FakeAnthropic`). A tool-use loop
//! whose tool really runs against the brain; the daily cap refusing a turn
//! before any call; a read-scope conversation that can't write; the
//! tool-call limit; a client that leaves mid-stream closing the upstream
//! request; owner-only routes. Runs only when `MB_TEST_DATABASE_URL` points
//! at a disposable database.

use std::sync::{Arc, RwLock};
use std::time::Duration;

use chrono::Utc;
use mb_fakes::FakeAnthropic;
use mb_fakes::anthropic::{Block, Reply};
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::chat::{ChatConfig, Event};
use mb_service::{Caller, Service, Status};
use mb_store::Store;
use mb_store::mind as m;
use serde_json::{Value, json};

const OWNER: &str = "owner-token-for-chat-tests-0123456789";
const KEY: &str = "test-anthropic-key";
const WSOL: &str = "So11111111111111111111111111111111111111112";

/// The chat's settings (the cap) are shared: these tests take turns.
static CHAT: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct T {
    svc: Service,
    fake: FakeAnthropic,
    pool: String,
    _dir: tempfile::TempDir,
}

fn rand_suffix() -> String {
    let n: u64 = rand::random();
    bs58::encode(n.to_le_bytes()).into_string()
}

async fn setup(cap_usd: f64) -> Option<T> {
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
    let mut svc = Service::new(
        store.clone(),
        cg,
        OWNER,
        dir.path().to_path_buf(),
        Arc::new(RwLock::new(Status::default())),
        tx,
        Default::default(),
    );
    let fake = FakeAnthropic::start(KEY);
    svc.chat = ChatConfig::new(Some(KEY), &fake.url);
    m::set_setting(&store.pg, "chat.daily_usd", &json!(cap_usd), "owner")
        .await
        .unwrap();
    let pool = format!("Pool{}", rand_suffix());
    let mint = format!("Mint{}", rand_suffix());
    mb_store::universe::upsert_tokens(
        &store.pg,
        &[mb_store::universe::TokenUpsert {
            mint: mint.clone(),
            symbol: Some("CHT".into()),
            name: None,
            decimals: Some(6),
            coingecko_id: None,
            image_url: None,
        }],
    )
    .await
    .unwrap();
    mb_store::universe::upsert_pools(
        &store.pg,
        &[mb_store::universe::PoolUpsert {
            address: pool.clone(),
            dex: Some("pumpswap".into()),
            name: Some("CHT / SOL".into()),
            base_mint: mint,
            quote_mint: WSOL.into(),
            created_at: Some(Utc::now() - chrono::Duration::hours(3)),
            reserve_usd: Some(55_000.0),
            volume_h24_usd: Some(90_000.0),
            tx_h1: Some(321),
        }],
    )
    .await
    .unwrap();
    Some(T {
        svc,
        fake,
        pool,
        _dir: dir,
    })
}

async fn conversation(t: &T, scope: &str) -> i64 {
    let v = t
        .svc
        .chat_create(Caller::Owner, Some(scope), None)
        .await
        .unwrap();
    v["conversation"]["id"].as_i64().unwrap()
}

async fn turn(t: &T, id: i64, text: &str) -> Vec<Event> {
    let c = t.svc.chat_conversation(Caller::Owner, id).await.unwrap();
    let (tx, mut rx) = tokio::sync::mpsc::channel(4096);
    t.svc.chat_turn(c, text.into(), tx).await;
    let mut v = vec![];
    while let Ok(e) = rx.try_recv() {
        v.push(e);
    }
    v
}

fn kinds(ev: &[Event]) -> Vec<&'static str> {
    ev.iter().map(|e| e.name()).collect()
}

#[tokio::test]
async fn a_tool_use_loop_runs_the_real_tool_and_stores_the_turn() {
    let _g = CHAT.lock().await;
    let Some(t) = setup(1000.0).await else { return };
    t.fake.push(Reply::tool(
        "toolu_find1",
        "find",
        json!({"kind": "pools", "q": t.pool}),
    ));
    t.fake.push(Reply::text("One pool matches: CHT / SOL."));
    let id = conversation(&t, "read").await;
    let ev = turn(&t, id, "Which pool is CHT?").await;
    assert_eq!(
        kinds(&ev),
        [
            "start",
            "thinking",
            "text",
            "text",
            "tool_use",
            "tool_result",
            "text",
            "text",
            "done"
        ]
    );
    let Event::ToolUse { name, input, .. } = &ev[4] else {
        panic!()
    };
    assert_eq!(name, "find");
    assert_eq!(input["q"], json!(t.pool));
    let Event::ToolResult { ok, content, .. } = &ev[5] else {
        panic!()
    };
    assert!(*ok, "{content}");
    assert!(content.contains(&t.pool), "the tool really ran: {content}");

    // What went to the API: the tool's result went back with its id, and
    // the assistant turn (thinking block and signature) unchanged.
    let reqs = t.fake.requests();
    assert_eq!(reqs.len(), 2);
    let r0 = &reqs[0];
    assert_eq!(r0["model"], "claude-sonnet-5-5");
    assert_eq!(r0["thinking"]["type"], "adaptive");
    assert!(r0["thinking"].get("budget_tokens").is_none());
    assert_eq!(r0["tools"].as_array().unwrap().len(), 4);
    assert_eq!(r0["fallbacks"], "default");
    let msgs = reqs[1]["messages"].as_array().unwrap();
    assert_eq!(msgs.len(), 3);
    assert_eq!(msgs[1]["content"][0]["type"], "thinking");
    assert_eq!(msgs[1]["content"][0]["signature"], "sig-0-fake");
    let result = &msgs[2]["content"][0];
    assert_eq!(result["type"], "tool_result");
    assert_eq!(result["tool_use_id"], "toolu_find1");
    assert!(result["content"].as_str().unwrap().contains(&t.pool));
    assert!(result.get("is_error").is_none());

    // What was stored: four messages, two calls with their usage and cost.
    let v = t.svc.chat_get(Caller::Owner, id).await.unwrap();
    let stored = v["messages"].as_array().unwrap();
    let roles: Vec<&str> = stored.iter().map(|m| m["role"].as_str().unwrap()).collect();
    assert_eq!(roles, ["user", "assistant", "user", "assistant"]);
    assert_eq!(stored[1]["content"][2]["type"], "tool_use");
    assert_eq!(
        stored[3]["content"][0]["text"],
        "One pool matches: CHT / SOL."
    );
    let calls = v["calls"].as_array().unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0]["input_tokens"], 1000);
    assert_eq!(calls[0]["output_tokens"], 50);
    assert_eq!(calls[1]["input_tokens"], 1200);
    assert_eq!(calls[1]["output_tokens"], 80);
    assert_eq!(calls[1]["stop_reason"], "end_turn");
    let want = (1000.0 * 2.0 + 50.0 * 10.0 + 1200.0 * 2.0 + 80.0 * 10.0) / 1e6;
    let Event::Done {
        usage,
        stop_reason,
        spend,
    } = ev.last().unwrap()
    else {
        panic!()
    };
    assert_eq!(stop_reason, "end_turn");
    assert_eq!(usage.calls, 2);
    assert_eq!(usage.tool_calls, 1);
    assert!((usage.cost_usd - want).abs() < 1e-12);
    assert!((v["conversation"]["cost_usd"].as_f64().unwrap() - want).abs() < 1e-12);
    assert!(spend.today_usd >= want);
    assert_eq!(spend.cap_usd, 1000.0);
    assert_eq!(v["conversation"]["title"], "Which pool is CHT?");
}

#[tokio::test]
async fn writes_from_a_memo_scope_conversation_link_back_to_it() {
    let _g = CHAT.lock().await;
    let Some(t) = setup(1000.0).await else { return };
    let item = m::agenda_put(
        &t.svc.store.pg,
        &format!("pool:{}", t.pool),
        "chat_test",
        "worth a look",
        0.5,
        &json!([]),
        3600,
    )
    .await
    .unwrap();
    t.fake.push(Reply::tool(
        "toolu_claim",
        "run",
        json!({"action": "agenda.claim", "args": {"id": item}}),
    ));
    t.fake.push(Reply::text("Claimed it."));
    let id = conversation(&t, "memo").await;
    let ev = turn(&t, id, "Claim that agenda item").await;
    let Some(Event::ToolResult { ok, content, .. }) =
        ev.iter().find(|e| matches!(e, Event::ToolResult { .. }))
    else {
        panic!("{ev:?}")
    };
    assert!(*ok, "{content}");
    let got = m::agenda_get(&t.svc.store.pg, item).await.unwrap().unwrap();
    assert_eq!(
        got.claimed_by.as_deref(),
        Some(format!("agent:chat.{id}").as_str())
    );
    let v = t.svc.chat_get(Caller::Owner, id).await.unwrap();
    assert_eq!(v["links"]["agenda"][0]["id"], json!(item));
}

#[tokio::test]
async fn the_cap_refuses_a_turn_without_calling_the_model() {
    let _g = CHAT.lock().await;
    let Some(t) = setup(0.0).await else { return };
    t.fake.push(Reply::text("never sent"));
    let id = conversation(&t, "read").await;
    let ev = turn(&t, id, "Hello").await;
    assert_eq!(kinds(&ev), ["start", "error"]);
    let Event::Error { message, spend } = &ev[1] else {
        panic!()
    };
    assert!(message.contains("daily cap"), "{message}");
    assert_eq!(spend.unwrap().cap_usd, 0.0);
    assert_eq!(t.fake.calls(), 0, "no API call at the cap");
    let v = t.svc.chat_get(Caller::Owner, id).await.unwrap();
    assert!(v["calls"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn a_read_scope_conversation_cannot_write() {
    let _g = CHAT.lock().await;
    let Some(t) = setup(1000.0).await else { return };
    let memo = json!({"subject": format!("pool:{}", t.pool), "title": "A note",
        "sections": [{"heading": "Why", "statements": [{"text": "It trades.", "cites": []}]}]});
    t.fake.push(Reply::tool(
        "toolu_memo",
        "run",
        json!({"action": "memo.submit", "args": {"memo": memo}}),
    ));
    t.fake
        .push(Reply::text("I can't write memos in this conversation."));
    let id = conversation(&t, "read").await;
    let ev = turn(&t, id, "Write a memo about it").await;
    assert_eq!(kinds(&ev).last(), Some(&"done"));
    let Some(Event::ToolResult { ok, content, .. }) =
        ev.iter().find(|e| matches!(e, Event::ToolResult { .. }))
    else {
        panic!("{ev:?}")
    };
    assert!(!ok);
    assert!(content.contains("needs the memo scope"), "{content}");
    let sent = &t.fake.requests()[1]["messages"][2]["content"][0];
    assert_eq!(sent["is_error"], true);
    let memos: (i64,) = sqlx::query_as("SELECT count(*) FROM memos WHERE session = $1")
        .bind(format!("chat:{id}"))
        .fetch_one(&t.svc.store.pg)
        .await
        .unwrap();
    assert_eq!(memos.0, 0);
}

#[tokio::test]
async fn a_turn_stops_at_the_tool_call_limit() {
    let _g = CHAT.lock().await;
    let Some(t) = setup(1000.0).await else { return };
    t.fake.repeat(Reply {
        blocks: vec![Block::ToolUse {
            id: "toolu_again".into(),
            name: "status".into(),
            input: json!({}),
        }],
        stop_reason: "tool_use".into(),
        input_tokens: 100,
        output_tokens: 10,
    });
    let id = conversation(&t, "read").await;
    let ev = turn(&t, id, "Keep checking").await;
    let results: Vec<bool> = ev
        .iter()
        .filter_map(|e| match e {
            Event::ToolResult { ok, .. } => Some(*ok),
            _ => None,
        })
        .collect();
    let max = mb_service::chat::MAX_TOOL_CALLS;
    assert_eq!(results.iter().filter(|ok| **ok).count(), max);
    assert_eq!(results.len(), max + 2, "two refused after the limit");
    assert_eq!(
        t.fake.calls(),
        max + 2,
        "one call to answer after the limit, then stop"
    );
    let Event::Done {
        stop_reason, usage, ..
    } = ev.last().unwrap()
    else {
        panic!("{ev:?}")
    };
    assert_eq!(stop_reason, "tool_limit");
    assert_eq!(usage.tool_calls as usize, max);
    // The history stays valid: the next turn's request is accepted.
    t.fake.push(Reply::text("Done checking."));
    let ev = turn(&t, id, "Stop now").await;
    assert_eq!(kinds(&ev).last(), Some(&"done"), "{ev:?}");
}

#[tokio::test]
async fn without_a_key_the_chat_says_so() {
    let _g = CHAT.lock().await;
    let Some(mut t) = setup(1000.0).await else {
        return;
    };
    t.svc.chat = ChatConfig::new(None, &t.fake.url);
    let id = conversation(&t, "read").await;
    let ev = turn(&t, id, "Hello").await;
    let Event::Error { message, .. } = &ev[1] else {
        panic!()
    };
    assert!(message.contains("isn't set up"), "{message}");
    assert_eq!(t.fake.calls(), 0);
    // A refused key is a plain message too.
    t.svc.chat = ChatConfig::new(Some("wrong-key"), &t.fake.url);
    let ev = turn(&t, id, "Hello again").await;
    let Event::Error { message, .. } = ev.last().unwrap() else {
        panic!("{ev:?}")
    };
    assert_eq!(message, "The Anthropic API key was refused.");
}

async fn serve(svc: Service) -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    let app = mb_service::http::router(svc, None);
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    format!("http://{addr}")
}

#[tokio::test]
async fn a_client_that_leaves_stops_the_upstream_request() {
    let _g = CHAT.lock().await;
    let Some(t) = setup(1000.0).await else { return };
    t.fake.hang(true);
    let id = conversation(&t, "read").await;
    let base = serve(t.svc.clone()).await;
    let http = reqwest::Client::new();
    let mut r = http
        .post(format!("{base}/api/chat/conversations/{id}/messages"))
        .bearer_auth(OWNER)
        .json(&json!({"text": "Think for a long time"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(
        r.headers()["content-type"].to_str().unwrap(),
        "text/event-stream"
    );
    let mut seen = String::new();
    while !seen.contains("Thinking about it") {
        let c = tokio::time::timeout(Duration::from_secs(10), r.chunk())
            .await
            .expect("the stream moves")
            .unwrap()
            .expect("more of the stream");
        seen.push_str(&String::from_utf8_lossy(&c));
    }
    assert!(seen.contains("event: start"));
    assert!(seen.contains("event: text"));
    assert_eq!(t.fake.streams_dropped(), 0);
    drop(r);
    let t0 = std::time::Instant::now();
    while t.fake.streams_dropped() == 0 {
        assert!(
            t0.elapsed() < Duration::from_secs(10),
            "the upstream request was not closed"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    // The call's input was counted when it started.
    let v = t.svc.chat_get(Caller::Owner, id).await.unwrap();
    assert_eq!(v["calls"][0]["input_tokens"], 900);
    assert!(v["calls"][0]["cost_usd"].as_f64().unwrap() > 0.0);
    // Only the owner's message was stored; the next turn goes on cleanly.
    assert_eq!(v["messages"].as_array().unwrap().len(), 1);
    t.fake.hang(false);
    t.fake.push(Reply::text("Back."));
    let ev = turn(&t, id, "Are you there?").await;
    assert_eq!(kinds(&ev).last(), Some(&"done"), "{ev:?}");
}

/// Review 20261208 (C2/G4): calls that can't run (cut off by the length
/// limit here) don't count as tool calls, so the turn's model calls are
/// capped on their own: it stops after `MAX_MODEL_CALLS`, not at the
/// daily cap.
#[tokio::test]
async fn a_turn_whose_calls_never_run_stops_at_the_model_call_limit() {
    let _g = CHAT.lock().await;
    let Some(t) = setup(1000.0).await else { return };
    t.fake.repeat(Reply {
        blocks: vec![Block::ToolUse {
            id: "toolu_cut".into(),
            name: "find".into(),
            input: json!({"kind": "pools"}),
        }],
        stop_reason: "max_tokens".into(),
        input_tokens: 100,
        output_tokens: 10,
    });
    let id = conversation(&t, "read").await;
    let ev = turn(&t, id, "Find everything").await;
    let max = mb_service::chat::MAX_MODEL_CALLS;
    assert_eq!(t.fake.calls(), max, "no more model calls than the limit");
    let Event::Done {
        stop_reason, usage, ..
    } = ev.last().unwrap()
    else {
        panic!("{ev:?}")
    };
    assert_eq!(stop_reason, "call_limit");
    assert_eq!(usage.calls as usize, max);
    assert_eq!(usage.tool_calls, 0, "none of them ran");
}

/// Review 20261208 (C3/G3): one turn per conversation at a time. A second
/// turn while the first streams is refused without calling the model, and
/// the conversation is free again once the first ends.
#[tokio::test]
async fn a_conversation_runs_one_turn_at_a_time() {
    let _g = CHAT.lock().await;
    let Some(t) = setup(1000.0).await else { return };
    t.fake.hang(true);
    let id = conversation(&t, "read").await;
    let base = serve(t.svc.clone()).await;
    let mut r = reqwest::Client::new()
        .post(format!("{base}/api/chat/conversations/{id}/messages"))
        .bearer_auth(OWNER)
        .json(&json!({"text": "Think for a long time"}))
        .send()
        .await
        .unwrap();
    let mut seen = String::new();
    while !seen.contains("Thinking about it") {
        let c = tokio::time::timeout(Duration::from_secs(10), r.chunk())
            .await
            .expect("the stream moves")
            .unwrap()
            .expect("more of the stream");
        seen.push_str(&String::from_utf8_lossy(&c));
    }
    let calls = t.fake.calls();
    let ev = turn(&t, id, "Me too").await;
    let Event::Error { message, .. } = ev.last().unwrap() else {
        panic!("{ev:?}")
    };
    assert!(
        message.contains("already has a reply in progress"),
        "{message}"
    );
    assert_eq!(t.fake.calls(), calls, "the second turn made no call");
    // Another conversation isn't held up.
    t.fake.hang(false);
    t.fake.push(Reply::text("Other."));
    let other = conversation(&t, "read").await;
    let ev = turn(&t, other, "Hello").await;
    assert_eq!(kinds(&ev).last(), Some(&"done"), "{ev:?}");
    // The first turn's client leaves: the conversation is free again.
    drop(r);
    let t0 = std::time::Instant::now();
    loop {
        t.fake.push(Reply::text("Back."));
        let ev = turn(&t, id, "Now?").await;
        if kinds(&ev).last() == Some(&"done") {
            break;
        }
        assert!(t0.elapsed() < Duration::from_secs(10), "still busy: {ev:?}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Review 20261208-114631 (F3): each tool result is stored as its call
/// returns. The client leaves while the second of two calls runs: the
/// first call's real result is what the model gets on the next turn, and
/// only the second is reported as interrupted.
#[tokio::test]
async fn a_call_that_finished_before_the_client_left_keeps_its_result() {
    let _g = CHAT.lock().await;
    let Some(mut t) = setup(1000.0).await else {
        return;
    };
    t.svc.chat = ChatConfig::new(Some(KEY), &t.fake.url)
        .with_slow_call("toolu_slow", Duration::from_secs(120));
    t.fake.push(Reply {
        blocks: vec![
            Block::ToolUse {
                id: "toolu_first".into(),
                name: "find".into(),
                input: json!({"kind": "pools", "q": t.pool}),
            },
            Block::ToolUse {
                id: "toolu_slow".into(),
                name: "status".into(),
                input: json!({}),
            },
        ],
        stop_reason: "tool_use".into(),
        input_tokens: 100,
        output_tokens: 10,
    });
    let id = conversation(&t, "read").await;
    let base = serve(t.svc.clone()).await;
    let mut r = reqwest::Client::new()
        .post(format!("{base}/api/chat/conversations/{id}/messages"))
        .bearer_auth(OWNER)
        .json(&json!({"text": "Look up the pool and the status"}))
        .send()
        .await
        .unwrap();
    let mut seen = String::new();
    while !seen.contains("event: tool_result") {
        let c = tokio::time::timeout(Duration::from_secs(10), r.chunk())
            .await
            .expect("the stream moves")
            .unwrap()
            .expect("more of the stream");
        seen.push_str(&String::from_utf8_lossy(&c));
    }
    assert!(seen.contains("toolu_first"), "{seen}");
    // The second call is running (slow): the client leaves.
    drop(r);
    let t0 = std::time::Instant::now();
    loop {
        t.fake.push(Reply::text("Back."));
        let ev = turn(&t, id, "Still there?").await;
        if kinds(&ev).last() == Some(&"done") {
            break;
        }
        assert!(t0.elapsed() < Duration::from_secs(10), "still busy: {ev:?}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    // What the model got: the first call's real result, the second
    // marked as interrupted, then the owner's new message, in one user
    // message after the assistant's.
    let reqs = t.fake.requests();
    let msgs = reqs.last().unwrap()["messages"].as_array().unwrap().clone();
    assert_eq!(msgs.len(), 3, "{msgs:?}");
    let user = msgs[2]["content"].as_array().unwrap();
    assert_eq!(user[0]["tool_use_id"], "toolu_first");
    assert!(user[0].get("is_error").is_none(), "{:?}", user[0]);
    assert!(
        user[0]["content"].as_str().unwrap().contains(&t.pool),
        "the real result: {:?}",
        user[0]
    );
    assert_eq!(user[1]["tool_use_id"], "toolu_slow");
    assert_eq!(user[1]["is_error"], true);
    assert!(
        user[1]["content"].as_str().unwrap().contains("interrupted"),
        "{:?}",
        user[1]
    );
    assert_eq!(user[2]["text"], "Still there?");
}

/// Review 20261208-114631 (F8): a tool call streamed to the owner that the
/// final message leaves out (before a fallback switch, or in a refusal)
/// gets a "not run" result, so the screen never shows a call waiting.
#[tokio::test]
async fn streamed_calls_that_never_run_are_closed_with_a_reason() {
    let _g = CHAT.lock().await;
    let Some(t) = setup(1000.0).await else { return };
    // A fallback after a call: the call is dropped by the echo rule.
    t.fake.push(Reply {
        blocks: vec![
            Block::ToolUse {
                id: "toolu_before".into(),
                name: "find".into(),
                input: json!({"kind": "pools"}),
            },
            Block::Fallback {
                from: "claude-sonnet-5-5".into(),
                to: "claude-sonnet-5".into(),
            },
            Block::Text("Here is the answer.".into()),
        ],
        stop_reason: "end_turn".into(),
        input_tokens: 100,
        output_tokens: 10,
    });
    let id = conversation(&t, "read").await;
    let ev = turn(&t, id, "Find pools").await;
    let pos_use = ev
        .iter()
        .position(|e| matches!(e, Event::ToolUse { id, .. } if id == "toolu_before"))
        .unwrap_or_else(|| panic!("{ev:?}"));
    let Some(Event::ToolResult {
        id: rid,
        ok,
        content,
        name,
    }) = ev[pos_use..]
        .iter()
        .find(|e| matches!(e, Event::ToolResult { .. }))
    else {
        panic!("no result for the dropped call: {ev:?}")
    };
    assert_eq!(rid, "toolu_before");
    assert_eq!(name, "find");
    assert!(!ok);
    assert!(content.starts_with("Not run"), "{content}");
    assert_eq!(kinds(&ev).last(), Some(&"done"));
    assert_eq!(t.fake.calls(), 1, "the dropped call didn't run");

    // A refusal with a call in it: the call is closed before the error.
    t.fake.push(Reply {
        blocks: vec![Block::ToolUse {
            id: "toolu_refused".into(),
            name: "status".into(),
            input: json!({}),
        }],
        stop_reason: "refusal".into(),
        input_tokens: 100,
        output_tokens: 10,
    });
    let ev = turn(&t, id, "Status?").await;
    let k = kinds(&ev);
    assert_eq!(
        &k[k.len() - 3..],
        ["tool_use", "tool_result", "error"],
        "{ev:?}"
    );
    let Event::ToolResult {
        id, ok, content, ..
    } = &ev[ev.len() - 2]
    else {
        panic!()
    };
    assert_eq!(id, "toolu_refused");
    assert!(!ok);
    assert!(content.contains("refusal"), "{content}");
}

#[tokio::test]
async fn only_the_owner_reaches_the_chat() {
    let _g = CHAT.lock().await;
    let Some(t) = setup(1000.0).await else { return };
    let id = conversation(&t, "read").await;
    let base = serve(t.svc.clone()).await;
    let http = reqwest::Client::new();
    for token in [None, Some("mba_notarealkey"), Some("wrong-owner-token")] {
        let with = |r: reqwest::RequestBuilder| match token {
            Some(k) => r.bearer_auth(k),
            None => r,
        };
        let a = with(http.get(format!("{base}/api/chat")))
            .send()
            .await
            .unwrap();
        let b = with(http.post(format!("{base}/api/chat/conversations")))
            .json(&json!({"scope": "read"}))
            .send()
            .await
            .unwrap();
        let c = with(http.get(format!("{base}/api/chat/conversations/{id}")))
            .send()
            .await
            .unwrap();
        let d = with(http.post(format!("{base}/api/chat/conversations/{id}/messages")))
            .json(&json!({"text": "hi"}))
            .send()
            .await
            .unwrap();
        for r in [a, b, c, d] {
            assert!(
                r.status() == 401 || r.status() == 403,
                "{token:?}: {}",
                r.status()
            );
        }
    }
    assert_eq!(t.fake.calls(), 0);
    // The owner gets through; an owner can't pick the owner scope.
    let ok = http
        .get(format!("{base}/api/chat"))
        .bearer_auth(OWNER)
        .send()
        .await
        .unwrap();
    assert_eq!(ok.status(), 200);
    let v: Value = ok.json().await.unwrap();
    assert_eq!(v["configured"], true);
    assert_eq!(v["model"], "claude-sonnet-5-5");
    let bad = http
        .post(format!("{base}/api/chat/conversations"))
        .bearer_auth(OWNER)
        .json(&json!({"scope": "owner"}))
        .send()
        .await
        .unwrap();
    assert_eq!(bad.status(), 400);
}

/// One short turn against the real Claude API, to confirm the wire format
/// (streaming, a tool call and its result, usage). Ignored: it costs a few
/// cents. Run by hand:
/// `ANTHROPIC_API_KEY=<key> cargo test -p mb-service --test chat -- --ignored real_api`
/// (with `MB_TEST_DATABASE_URL`). The turn is capped at $0.05 over what
/// the test database has already spent today.
#[tokio::test]
#[ignore]
async fn real_api_one_turn_with_a_tool_call() {
    let _g = CHAT.lock().await;
    let Some(mut t) = setup(1000.0).await else {
        return;
    };
    let key = std::env::var("ANTHROPIC_API_KEY").expect("ANTHROPIC_API_KEY");
    t.svc.chat = ChatConfig::new(Some(&key), "https://api.anthropic.com");
    let spent = mb_store::chat::spent_today(&t.svc.store.pg).await.unwrap();
    m::set_setting(
        &t.svc.store.pg,
        "chat.daily_usd",
        &json!(spent + 0.05),
        "owner",
    )
    .await
    .unwrap();
    let id = conversation(&t, "read").await;
    let ev = turn(
        &t,
        id,
        "Call the status tool once, then reply with just the word OK.",
    )
    .await;
    for e in &ev {
        match e {
            Event::Text { .. } | Event::Thinking { .. } => {}
            other => eprintln!("{}", serde_json::to_string(other).unwrap()),
        }
    }
    let names = kinds(&ev);
    assert!(names.contains(&"tool_use"), "{names:?}");
    assert!(names.contains(&"tool_result"), "{names:?}");
    let Event::Done { usage, .. } = ev.last().unwrap() else {
        panic!("{ev:?}")
    };
    eprintln!("usage: {}", serde_json::to_string(usage).unwrap());
    assert!(usage.calls >= 2 && usage.input_tokens > 0 && usage.cost_usd < 0.05);
}
