//! The `mb-signer` binary over its socket: the protocol, the socket's mode,
//! and that the key never appears in its output or its journal.

mod common;

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use common::*;
use mb_signer::key::SessionKey;
use mb_swig::mandate::{Mandate, Mode};
use serde_json::{Value, json};
use solana_address::Address;
use solana_instruction::{AccountMeta, Instruction};

struct Proc {
    child: Child,
    dir: tempfile::TempDir,
    key: Option<String>,
    extra: Vec<(String, String)>,
}

impl Proc {
    fn path(&self, f: &str) -> PathBuf {
        self.dir.path().join(f)
    }

    /// Starts the signer in a new directory. The anchor key's Keychain
    /// lookup is off unless `extra` sets `MB_ANCHOR_KEYSTORE` (tests never
    /// reach a real keychain).
    fn start(key: Option<&str>, extra: &[(&str, String)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut m = Mandate::c2_default();
        m.mode = Mode::Direct;
        std::fs::write(dir.path().join("mandate.json"), m.to_json()).unwrap();
        let key = key.map(String::from);
        let extra: Vec<(String, String)> = extra
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        let child = Self::spawn(dir.path(), key.as_deref(), &extra);
        Self {
            child,
            dir,
            key,
            extra,
        }
    }

    /// Stops the signer and starts it again on the same files.
    fn restart(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(self.path("s.sock"));
        self.child = Self::spawn(self.dir.path(), self.key.as_deref(), &self.extra);
        self.wait_for_socket();
    }

    fn spawn(dir: &Path, key: Option<&str>, extra: &[(String, String)]) -> Child {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_mb-signer"));
        cmd.env_remove("MB_SIGNER_KEY")
            .env_remove("MB_ANCHOR_KEY")
            .env("MB_ANCHOR_KEYSTORE", "none")
            .env("MB_SIGNER_SOCKET", dir.join("s.sock"))
            .env("MB_SIGNER_MANDATE", dir.join("mandate.json"))
            .env("MB_SIGNER_JOURNAL", dir.join("journal.jsonl"))
            .stdin(Stdio::null())
            .stdout(append(&dir.join("stdout")))
            .stderr(append(&dir.join("stderr")));
        if let Some(k) = key {
            cmd.env("MB_SIGNER_KEY", k);
        }
        for (k, v) in extra {
            cmd.env(k, v);
        }
        cmd.spawn().unwrap()
    }

    fn wait_for_socket(&mut self) {
        let t0 = Instant::now();
        while !self.path("s.sock").exists() {
            if let Some(s) = self.child.try_wait().unwrap() {
                panic!(
                    "mb-signer exited ({s}): {}",
                    std::fs::read_to_string(self.path("stderr")).unwrap()
                );
            }
            assert!(t0.elapsed() < Duration::from_secs(20), "no socket");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn output(&mut self) -> String {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let mut s = String::new();
        for f in ["stdout", "stderr", "journal.jsonl"] {
            s += &std::fs::read_to_string(self.path(f)).unwrap_or_default();
        }
        s
    }
}

fn append(p: &Path) -> std::fs::File {
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(p)
        .unwrap()
}

struct Conn(BufReader<UnixStream>);

impl Conn {
    fn open(p: &Path) -> Self {
        Self(BufReader::new(UnixStream::connect(p).unwrap()))
    }
    fn ask(&mut self, req: &Value) -> Value {
        let mut line = req.to_string();
        line.push('\n');
        self.0.get_mut().write_all(line.as_bytes()).unwrap();
        let mut out = String::new();
        self.0.read_line(&mut out).unwrap();
        serde_json::from_str(&out).unwrap()
    }
}

/// Every form the secret could take in text.
fn secret_forms(key: &SessionKey) -> Vec<String> {
    let b58 = key.insecure_base58();
    let bytes = bs58::decode(&b58).into_vec().unwrap();
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    vec![
        b58,
        bs58::encode(&bytes[..32]).into_string(),
        hex(&bytes[..32]),
        hex(&bytes),
        format!("{:?}", &bytes[..32]),
    ]
}

#[test]
fn serves_the_protocol_and_never_shows_the_key() {
    let key = SessionKey::generate();
    let me = key.pubkey();
    let mut p = Proc::start(Some(&key.insecure_base58()), &[]);
    p.wait_for_socket();
    let mode = std::fs::metadata(p.path("s.sock"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600, "socket mode {mode:o}");

    let mut c = Conn::open(&p.path("s.sock"));
    let v = c.ask(&json!({"op": "pubkey"}));
    assert_eq!(v, json!({"ok": true, "pubkey": me.to_string()}));
    let v = c.ask(&json!({"op": "mandate"}));
    assert_eq!(v["mandate"]["mode"], "direct");
    assert_eq!(v["left"]["lamports"], SOL / 2);

    let a = swap_accounts(me);
    let ok = unsigned(&[buy_exact(&a, SOL / 10)], &me);
    let v = c.ask(&json!({"op": "sign", "tx": b64(&ok), "purpose": "entry"}));
    assert_eq!(v["ok"], true, "{v}");
    let tx = from_b64(v["tx"].as_str().unwrap());
    assert!(tx.signatures[0].verify(me.as_ref(), &tx.message.serialize()));

    let bad = Instruction {
        program_id: Address::new_from_array([77; 32]),
        accounts: vec![AccountMeta::new(me, true)],
        data: vec![],
    };
    let v = c.ask(&json!({"op": "sign", "tx": b64(&unsigned(&[bad], &me)), "purpose": "x"}));
    assert_eq!(v["ok"], false);
    assert!(
        v["refused"]
            .as_str()
            .unwrap()
            .contains("not in the mandate")
    );
    let big = unsigned(&[buy_exact(&a, SOL)], &me);
    let v = c.ask(&json!({"op": "sign", "tx": b64(&big)}));
    assert!(
        v["refused"]
            .as_str()
            .unwrap()
            .contains("over the daily limit")
    );
    let v = c.ask(&json!({"op": "nope"}));
    assert_eq!(v["ok"], false);

    // A second client on the same socket.
    let mut c2 = Conn::open(&p.path("s.sock"));
    assert_eq!(c2.ask(&json!({"op": "pubkey"}))["ok"], true);

    let journal = std::fs::read_to_string(p.path("journal.jsonl")).unwrap();
    let verdicts: Vec<String> = journal
        .lines()
        .map(|l| {
            serde_json::from_str::<Value>(l).unwrap()["verdict"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(
        verdicts,
        ["ok", "ok", "signed", "refused", "refused", "error", "ok"]
    );

    let out = p.output();
    assert!(out.contains(&me.to_string()), "the public key is shown");
    for s in secret_forms(&key) {
        assert!(!out.contains(&s), "the key appears in output or journal");
    }
}

#[test]
fn without_a_key_and_the_keychain_off_it_stops() {
    let mut p = Proc::start(None, &[("MB_SIGNER_KEYSTORE", "none".into())]);
    let s = p.child.wait().unwrap();
    assert!(!s.success());
    assert!(p.output().contains("MB_SIGNER_KEY is not set"));
}

/// The first run generates the key and stores it through `security` (a
/// stand-in here that never touches a real keychain); the second run gets
/// the same key back. Neither shows it.
#[test]
fn generates_on_first_run_through_the_keychain() {
    let fake = tempfile::tempdir().unwrap();
    let d = fake.path().display();
    let script = format!(
        r#"#!/bin/sh
echo "$@" >> "{d}/argv.log"
if [ "$1" = "find-generic-password" ]; then
  if [ -f "{d}/item.hex" ]; then xxd -r -p "{d}/item.hex"; exit 0; fi
  exit 44
fi
if [ "$1" = "-q" ] && [ "$2" = "-i" ]; then
  read line
  echo "$line" | sed 's/.* -X //' > "{d}/item.hex"
  exit 0
fi
exit 1
"#
    );
    let sec = fake.path().join("security");
    std::fs::write(&sec, script).unwrap();
    std::fs::set_permissions(&sec, std::fs::Permissions::from_mode(0o755)).unwrap();
    let env = [("MB_SIGNER_SECURITY_BIN", sec.display().to_string())];

    let mut first = Proc::start(None, &env);
    first.wait_for_socket();
    let pk1 = Conn::open(&first.path("s.sock")).ask(&json!({"op": "pubkey"}))["pubkey"].clone();
    let out1 = first.output();
    assert!(out1.contains("Generated"), "{out1}");

    let mut second = Proc::start(None, &env);
    second.wait_for_socket();
    let pk2 = Conn::open(&second.path("s.sock")).ask(&json!({"op": "pubkey"}))["pubkey"].clone();
    let out2 = second.output();
    assert!(out2.contains("Keychain"), "{out2}");
    assert_eq!(pk1, pk2);

    let hex = std::fs::read_to_string(fake.path().join("item.hex")).unwrap();
    let b58: String = (0..hex.trim().len() / 2)
        .map(|i| u8::from_str_radix(&hex.trim()[2 * i..2 * i + 2], 16).unwrap() as char)
        .collect();
    let key = SessionKey::from_base58(&b58).unwrap();
    assert_eq!(key.pubkey().to_string(), pk1.as_str().unwrap());
    let argv = std::fs::read_to_string(fake.path().join("argv.log")).unwrap();
    for s in secret_forms(&key) {
        assert!(!out1.contains(&s) && !out2.contains(&s) && !argv.contains(&s));
    }
}

/// `init-key` stores a new key under the account named, prints only its
/// public key, never asks for a key back, and refuses when one exists.
#[test]
fn init_key_stores_a_new_key_and_never_overwrites() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path().display();
    // A stand-in `security`: one item in a file; add fails if it exists.
    let script = format!(
        r#"#!/bin/sh
echo "$@" >> "{d}/argv.log"
if [ "$1" = "-q" ] && [ "$2" = "-i" ]; then
  read line
  [ -f "{d}/item" ] && exit 45
  echo "$line" > "{d}/item"
  exit 0
fi
exit 1
"#
    );
    let sec = dir.path().join("security");
    std::fs::write(&sec, script).unwrap();
    std::fs::set_permissions(&sec, std::fs::Permissions::from_mode(0o755)).unwrap();
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_mb-signer"))
            .args(["init-key", "--account", "matrioshka/MB_SIGNER_KEY_PROD"])
            .env("MB_SIGNER_SECURITY_BIN", &sec)
            .output()
            .unwrap()
    };
    let out = run();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let pubkey = String::from_utf8(out.stdout).unwrap().trim().to_string();
    assert!(pubkey.parse::<Address>().is_ok(), "{pubkey}");
    let item = std::fs::read_to_string(dir.path().join("item")).unwrap();
    assert!(item.contains("-a \"matrioshka/MB_SIGNER_KEY_PROD\" -s \"secret-cli\""));
    let argv = std::fs::read_to_string(dir.path().join("argv.log")).unwrap();
    assert!(!argv.contains("find-generic-password"), "never read back");
    // The stored value is the hex of the base58 key: not on stdout.
    let hex = item.trim().rsplit(' ').next().unwrap().to_string();
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect();
    let secret = String::from_utf8(bytes).unwrap();
    let k = SessionKey::from_base58(&secret).unwrap();
    assert_eq!(k.pubkey().to_string(), pubkey);
    // Again: refused, the stored key kept.
    let again = run();
    assert!(!again.status.success());
    assert_eq!(
        std::fs::read_to_string(dir.path().join("item")).unwrap(),
        item
    );
}

/// The anchor key from `MB_ANCHOR_KEY`: `anchor_pubkey` and `sign_anchor`
/// over the socket, the daily cap (from `MB_ANCHOR_MAX_TX_PER_DAY`) still
/// reached after a restart, and the key never in the output or journal.
#[test]
fn the_anchor_key_from_the_environment_signs_anchors_and_is_never_shown() {
    let key = SessionKey::generate();
    let anchor = SessionKey::generate();
    let a = anchor.pubkey();
    let mut p = Proc::start(
        Some(&key.insecure_base58()),
        &[
            ("MB_ANCHOR_KEY", anchor.insecure_base58()),
            ("MB_ANCHOR_MAX_TX_PER_DAY", "1".into()),
        ],
    );
    p.wait_for_socket();
    let mut c = Conn::open(&p.path("s.sock"));
    let v = c.ask(&json!({"op": "anchor_pubkey"}));
    assert_eq!(
        v,
        json!({"ok": true, "pubkey": a.to_string(), "left": {"tx": 1, "lamports": 3_000_000}})
    );
    let memo = mb_anchor::memo_text(&[1; 32], 1, 3);
    let tx = mb_chain::anchor_tx(&a, &memo, solana_hash::Hash::new_from_array([2; 32]), 100);
    let v = c.ask(&json!({"op": "sign_anchor", "tx": b64(&tx)}));
    assert_eq!(v["ok"], true, "{v}");
    let signed = from_b64(v["tx"].as_str().unwrap());
    assert!(signed.signatures[0].verify(a.as_ref(), &signed.message.serialize()));
    let v = c.ask(&json!({"op": "sign_anchor", "tx": b64(&tx)}));
    assert!(
        v["refused"]
            .as_str()
            .unwrap()
            .contains("anchor cap reached"),
        "{v}"
    );

    p.restart();
    let mut c = Conn::open(&p.path("s.sock"));
    assert_eq!(c.ask(&json!({"op": "anchor_pubkey"}))["left"]["tx"], 0);
    let v = c.ask(&json!({"op": "sign_anchor", "tx": b64(&tx)}));
    assert!(
        v["refused"]
            .as_str()
            .unwrap()
            .contains("anchor cap reached"),
        "{v}"
    );

    let journal = std::fs::read_to_string(p.path("journal.jsonl")).unwrap();
    assert!(
        journal
            .lines()
            .all(|l| l.contains("\"account\":\"anchor\""))
    );
    let out = p.output();
    assert!(
        out.contains(&a.to_string()),
        "the anchor's public key is shown"
    );
    for s in secret_forms(&anchor).into_iter().chain(secret_forms(&key)) {
        assert!(!out.contains(&s), "a key appears in output or journal");
    }
}

/// `MB_SIGNER_ANCHOR_ONLY=1` with only `MB_ANCHOR_KEY`: no session key is
/// read or generated (the Keychain is never asked for one), anchors are
/// signed, the session key's ops refused; it won't start with a session key
/// set, or without an anchor key.
#[test]
fn anchor_only_runs_with_the_anchor_key_alone() {
    let anchor = SessionKey::generate();
    let a = anchor.pubkey();
    let dir = tempfile::tempdir().unwrap();
    let kc = fake_keychain(dir.path());
    let mut p = Proc::start(
        None,
        &[
            ("MB_SIGNER_ANCHOR_ONLY", "1".into()),
            ("MB_ANCHOR_KEY", anchor.insecure_base58()),
            ("MB_SIGNER_SECURITY_BIN", kc.display().to_string()),
        ],
    );
    p.wait_for_socket();
    let mut c = Conn::open(&p.path("s.sock"));
    assert_eq!(
        c.ask(&json!({"op": "anchor_pubkey"}))["pubkey"],
        a.to_string()
    );
    let memo = mb_anchor::memo_text(&[1; 32], 1, 3);
    let tx = mb_chain::anchor_tx(&a, &memo, solana_hash::Hash::new_from_array([2; 32]), 100);
    let v = c.ask(&json!({"op": "sign_anchor", "tx": b64(&tx)}));
    assert_eq!(v["ok"], true, "{v}");
    let v = c.ask(&json!({"op": "pubkey"}));
    assert_eq!(v, json!({"ok": false, "error": mb_signer::ANCHOR_ONLY}));
    let v = c.ask(&json!({"op": "sign", "tx": b64(&tx)}));
    assert_eq!(v, json!({"ok": false, "refused": mb_signer::ANCHOR_ONLY}));
    let out = p.output();
    assert!(out.contains("anchor-only"), "{out}");
    assert!(out.contains(&a.to_string()));
    for s in secret_forms(&anchor) {
        assert!(
            !out.contains(&s),
            "the anchor key appears in output or journal"
        );
    }
    // The Keychain was never asked for anything (a session key above all).
    assert!(
        !dir.path().join("argv.log").exists(),
        "anchor-only never looks for a session key"
    );

    // With a session key set as well: it refuses to start.
    let key = SessionKey::generate();
    let mut p = Proc::start(
        Some(&key.insecure_base58()),
        &[
            ("MB_SIGNER_ANCHOR_ONLY", "1".into()),
            ("MB_ANCHOR_KEY", anchor.insecure_base58()),
        ],
    );
    assert!(!p.child.wait().unwrap().success());
    let out = p.output();
    assert!(out.contains("unset MB_SIGNER_KEY"), "{out}");
    assert!(!p.path("s.sock").exists());
    // Without an anchor key: it refuses to start, and says what it needs.
    let mut p = Proc::start(None, &[("MB_SIGNER_ANCHOR_ONLY", "1".into())]);
    assert!(!p.child.wait().unwrap().success());
    let out = p.output();
    assert!(out.contains("needs the anchor key"), "{out}");
}

/// A stand-in `security` that keeps one item per account in a file
/// (`item-<account>.hex`) and logs its command lines. Never a real keychain.
fn fake_keychain(dir: &Path) -> PathBuf {
    let d = dir.display();
    let script = format!(
        r#"#!/bin/sh
echo "$@" >> "{d}/argv.log"
if [ "$1" = "find-generic-password" ]; then
  f="{d}/item-$(echo "$3" | tr / _).hex"
  if [ -f "$f" ]; then xxd -r -p "$f"; exit 0; fi
  exit 44
fi
exit 1
"#
    );
    let p = dir.join("security");
    std::fs::write(&p, script).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

/// Without `MB_ANCHOR_KEY` the anchor key comes from the Keychain item
/// `matrioshka/MB_ANCHOR_KEY` if it exists; it is never generated.
#[test]
fn the_anchor_key_comes_from_the_keychain_and_is_never_generated() {
    let fake = tempfile::tempdir().unwrap();
    let sec = fake_keychain(fake.path());
    let env = [
        ("MB_SIGNER_SECURITY_BIN", sec.display().to_string()),
        ("MB_ANCHOR_KEYSTORE", String::new()),
    ];
    let key = SessionKey::generate();

    let mut first = Proc::start(Some(&key.insecure_base58()), &env);
    first.wait_for_socket();
    let v = Conn::open(&first.path("s.sock")).ask(&json!({"op": "anchor_pubkey"}));
    assert_eq!(v, json!({"ok": false, "error": "no anchor key"}));
    assert!(first.output().contains("no anchor key"));
    let argv = std::fs::read_to_string(fake.path().join("argv.log")).unwrap();
    assert!(argv.contains("find-generic-password -a matrioshka/MB_ANCHOR_KEY -s secret-cli -w"));
    assert!(!argv.contains("-q -i"), "never generated: {argv}");

    let anchor = SessionKey::generate();
    let hex: String = anchor
        .insecure_base58()
        .bytes()
        .map(|b| format!("{b:02x}"))
        .collect();
    std::fs::write(fake.path().join("item-matrioshka_MB_ANCHOR_KEY.hex"), hex).unwrap();
    let mut second = Proc::start(Some(&key.insecure_base58()), &env);
    second.wait_for_socket();
    let v = Conn::open(&second.path("s.sock")).ask(&json!({"op": "anchor_pubkey"}));
    assert_eq!(v["pubkey"], anchor.pubkey().to_string(), "{v}");
    let out = second.output();
    assert!(out.contains("Keychain"), "{out}");
    for s in secret_forms(&anchor) {
        assert!(!out.contains(&s));
    }
}
