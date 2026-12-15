//! Measurement against the fake node: N round trips per method to the RPC
//! (metered) and to a sender's ping (not metered), p50/p90 from the
//! samples, labels and errors without URLs.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use mb_chain::ChainRpc;
use mb_chain::measure::{Target, measure, ping_url};
use mb_fakes::FakeSolana;

#[tokio::test]
async fn round_trips_to_the_rpc_and_the_sender_are_timed() {
    let node = FakeSolana::start();
    let sender = FakeSolana::start();
    let seen: Arc<Mutex<Vec<String>>> = Default::default();
    let s = seen.clone();
    let rpc = ChainRpc::new(&node.url, None)
        .with_meter(Arc::new(move |m: &str| s.lock().unwrap().push(m.into())));
    let targets = [
        Target::Rpc {
            label: "rpc".into(),
            rpc,
        },
        Target::Ping {
            label: "sender-0".into(),
            url: ping_url(&format!("{}fast", sender.url)),
        },
    ];
    let m = measure(&targets, 4, Duration::from_millis(1)).await;
    assert_eq!(m.len(), 3);
    let methods: Vec<(&str, &str)> = m
        .iter()
        .map(|x| (x.target.as_str(), x.method.as_str()))
        .collect();
    assert_eq!(
        methods,
        [
            ("rpc", "getSlot"),
            ("rpc", "getHealth"),
            ("sender-0", "ping")
        ]
    );
    for x in &m {
        assert_eq!((x.samples, x.ok, x.error.as_deref()), (4, 4, None), "{x:?}");
        let (p50, p90) = (x.p50_ms.unwrap(), x.p90_ms.unwrap());
        assert!(p50 > 0.0 && p50 <= p90 && p90 <= x.max_ms.unwrap());
    }
    // Every RPC sample is metered; the pings aren't.
    let seen = seen.lock().unwrap();
    assert_eq!(seen.iter().filter(|m| *m == "getSlot").count(), 4);
    assert_eq!(seen.iter().filter(|m| *m == "getHealth").count(), 4);
    assert_eq!(seen.len(), 8);
}

#[tokio::test]
async fn a_dead_endpoint_reports_its_error_without_the_url() {
    let rpc = ChainRpc::new("http://127.0.0.1:9/?api-key=SECRET", None);
    let targets = [
        Target::Rpc {
            label: "rpc".into(),
            rpc,
        },
        Target::Ping {
            label: "sender-0".into(),
            url: "http://127.0.0.1:9/ping?api-key=SECRET".into(),
        },
    ];
    let m = measure(&targets, 2, Duration::ZERO).await;
    for x in &m {
        assert_eq!((x.ok, x.p50_ms), (0, None));
        let e = x.error.as_deref().unwrap();
        assert!(!e.contains("SECRET") && !e.contains("127.0.0.1"), "{e}");
    }
    assert!(!format!("{targets:?}").contains("SECRET"));
}
