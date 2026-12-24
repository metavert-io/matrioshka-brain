//! Every streaming connection the site holds open, under one set of caps
//! (threat model TM-1: Fly cuts the app off at 500 connections, so streams
//! must never be able to take them all): `/api/events` and
//! `/api/v1/stream` (WebSockets) and `/api/v1/feed` (Server-Sent Events).
//!
//! - In all: `community.fast.stream_max` (150), well under Fly's 500, so
//!   pages and API calls always have room.
//! - Per visitor address (as every per-visitor limit counts it,
//!   `relay::client_ip`): `community.fast.stream_per_ip` (3), for callers
//!   without a key and with a developer key.
//! - Per developer key: `community.fast.stream_per_key` (2); per partner key
//!   (`mbc_`, an app's server relaying to its users, so not counted per
//!   address): `community.fast.stream_per_partner` (10).
//! - The owner's token is counted in all but never refused.
//! - Callers without a key may hold at most two thirds of the places in all
//!   ([`Limits::keyless`]), so developer and partner keys always find room;
//!   and an IPv6 caller's streams count by its /48, not its /64, so one
//!   allocation can't take the keyless places with many /64s (threat model
//!   TM-55).
//!
//! The limits are read from the settings at most every [`LIMITS_TTL`]. A
//! place is held for as long as its connection lives and given back when it
//! drops. Each endpoint also pings (or sends a heartbeat) and ends a
//! connection whose client stopped answering or reading.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::http::HeaderMap;

use crate::Service;
use crate::community::{dev, relay};
use crate::settings::{self, Settings};

/// How long the limits read from the settings are reused.
pub const LIMITS_TTL: Duration = Duration::from_secs(30);

/// The caps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub total: usize,
    pub per_ip: usize,
    pub per_key: usize,
    pub per_partner: usize,
}

impl Limits {
    pub fn from_settings(st: &Settings) -> Limits {
        let n = |k: &str| st.i64(k).max(0) as usize;
        Limits {
            total: n("community.fast.stream_max"),
            per_ip: n("community.fast.stream_per_ip"),
            per_key: n("community.fast.stream_per_key"),
            per_partner: n("community.fast.stream_per_partner"),
        }
    }
}

impl Limits {
    /// The places callers without a key may hold in all: two thirds.
    pub fn keyless(&self) -> usize {
        self.total * 2 / 3
    }
}

impl Default for Limits {
    fn default() -> Limits {
        Limits::from_settings(&Settings::defaults())
    }
}

/// What a stream counts an address as: an IPv6 /64 (as every per-visitor
/// limit gives it) as its /48; anything else as it is.
pub fn stream_block(addr: &str) -> String {
    let Some(net) = addr.strip_suffix("/64") else {
        return addr.to_string();
    };
    match net.parse::<std::net::Ipv6Addr>() {
        Ok(v6) => {
            let s = v6.segments();
            format!(
                "{}/48",
                std::net::Ipv6Addr::new(s[0], s[1], s[2], 0, 0, 0, 0, 0)
            )
        }
        Err(_) => addr.to_string(),
    }
}

/// Who holds a connection, for the caps.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Holder {
    Owner,
    /// A partner app, by name.
    Partner(String),
    /// A developer key, by id (and the address it connects from).
    Developer(i64, String),
    /// No key: its address.
    Visitor(String),
}

/// Why a connection wasn't opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Every place on the site is taken.
    Site,
    /// This address holds its share.
    Visitor,
    /// This key holds its share.
    Key,
    /// The places for callers without a key are taken.
    Keyless,
}

impl Refused {
    pub fn words(self, l: &Limits) -> String {
        match self {
            Refused::Site => {
                "The site has as many live streams open as it allows; try again in a minute.".into()
            }
            Refused::Visitor => format!(
                "At most {} live streams may be open from one address; close one first.",
                l.per_ip
            ),
            Refused::Key => {
                "This key has as many live streams open as it may; close one first.".into()
            }
            Refused::Keyless => {
                "The site has as many live streams without a key open as it allows; try again in a minute, or use a developer key.".into()
            }
        }
    }
}

#[derive(Default)]
struct Inner {
    total: usize,
    counts: HashMap<String, usize>,
    limits: Option<(Limits, Instant)>,
}

/// The open connections, counted (cheap to clone; one per service).
#[derive(Clone, Default)]
pub struct Conns(Arc<Mutex<Inner>>);

/// One connection's place; given back when it drops.
pub struct Conn {
    conns: Conns,
    keys: Vec<String>,
}

impl Drop for Conn {
    fn drop(&mut self) {
        let mut g = self.conns.lock();
        g.total = g.total.saturating_sub(1);
        for k in &self.keys {
            if let Some(n) = g.counts.get_mut(k) {
                *n = n.saturating_sub(1);
                if *n == 0 {
                    g.counts.remove(k);
                }
            }
        }
    }
}

impl Conns {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A place for one more connection, if the caps allow it.
    pub fn open(&self, who: &Holder, l: &Limits) -> Result<Conn, Refused> {
        let mut g = self.lock();
        let keys: Vec<(String, usize, Refused)> = match who {
            Holder::Owner => vec![],
            Holder::Partner(n) => vec![(format!("p:{n}"), l.per_partner, Refused::Key)],
            Holder::Developer(id, ip) => vec![
                (format!("k:{id}"), l.per_key, Refused::Key),
                (
                    format!("a:{}", stream_block(ip)),
                    l.per_ip,
                    Refused::Visitor,
                ),
            ],
            Holder::Visitor(ip) => vec![
                (
                    format!("a:{}", stream_block(ip)),
                    l.per_ip,
                    Refused::Visitor,
                ),
                ("keyless".to_string(), l.keyless(), Refused::Keyless),
            ],
        };
        if *who != Holder::Owner {
            if g.total >= l.total {
                return Err(Refused::Site);
            }
            for (k, cap, why) in &keys {
                if g.counts.get(k).copied().unwrap_or(0) >= *cap {
                    return Err(*why);
                }
            }
        }
        g.total += 1;
        for (k, _, _) in &keys {
            *g.counts.entry(k.clone()).or_default() += 1;
        }
        Ok(Conn {
            conns: self.clone(),
            keys: keys.into_iter().map(|k| k.0).collect(),
        })
    }

    /// Connections open now, in all.
    pub fn open_now(&self) -> usize {
        self.lock().total
    }

    /// The limits in force (from the settings, reused for [`LIMITS_TTL`]).
    pub async fn limits(&self, svc: &Service) -> Limits {
        if let Some((l, at)) = self.lock().limits
            && at.elapsed() < LIMITS_TTL
        {
            return l;
        }
        let l = match settings::load(&svc.store.pg).await {
            Ok(st) => Limits::from_settings(&st),
            Err(e) => {
                tracing::warn!(error = %e, "streams: reading the settings failed; the default caps apply");
                Limits::default()
            }
        };
        self.lock().limits = Some((l, Instant::now()));
        l
    }

    /// Forgets the limits read (after a settings change; tests).
    pub fn forget_limits(&self) {
        self.lock().limits = None;
    }
}

/// Who a request is, for the caps: the owner, a partner, a developer key
/// that identifies (staked), else its address.
pub async fn holder(svc: &Service, h: &HeaderMap) -> Holder {
    let ip = relay::client_ip(h);
    let token = dev::bearer(h);
    if svc.caller(token) == crate::Caller::Owner {
        return Holder::Owner;
    }
    match token {
        Some(t) if t.starts_with(dev::TOKEN_PREFIX) => match svc.dev.identify(svc, t, &ip).await {
            Some(k) => Holder::Developer(k.id, ip),
            None => Holder::Visitor(ip),
        },
        Some(t) if t.starts_with("mbc_") => match svc.who(Some(t)).await {
            crate::v1::Who::Client(c) => Holder::Partner(c.name.clone()),
            _ => Holder::Visitor(ip),
        },
        _ => Holder::Visitor(ip),
    }
}

/// A place for a streaming request (the hook `/api/events`,
/// `/api/v1/stream` and `/api/v1/feed` share), or why not in words.
pub async fn place(svc: &Service, h: &HeaderMap) -> Result<Conn, String> {
    let who = holder(svc, h).await;
    let conns = svc.dev.conns();
    let l = conns.limits(svc).await;
    conns.open(&who, &l).map_err(|r| r.words(&l))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l() -> Limits {
        Limits {
            total: 5,
            per_ip: 2,
            per_key: 1,
            per_partner: 3,
        }
    }

    #[test]
    fn the_defaults_stay_well_under_flys_limit() {
        let d = Limits::default();
        assert_eq!(
            (d.total, d.per_ip, d.per_key, d.per_partner),
            (150, 3, 2, 10)
        );
        assert!(d.total < 500 / 2);
    }

    #[test]
    fn an_address_holds_its_share_and_gets_it_back() {
        let c = Conns::default();
        let v = Holder::Visitor("1.2.3.4".into());
        let a = c.open(&v, &l()).unwrap();
        let _b = c.open(&v, &l()).unwrap();
        assert_eq!(c.open(&v, &l()).err(), Some(Refused::Visitor));
        assert!(
            c.open(&Holder::Visitor("5.6.7.8".into()), &l()).is_ok(),
            "another address may"
        );
        drop(a);
        assert!(c.open(&v, &l()).is_ok(), "given back when it drops");
    }

    #[test]
    fn a_key_holds_its_share_and_its_address_too() {
        let c = Conns::default();
        let k = Holder::Developer(7, "1.2.3.4".into());
        let _a = c.open(&k, &l()).unwrap();
        assert_eq!(c.open(&k, &l()).err(), Some(Refused::Key));
        // Another key from the same address: one more fits, then the address is full.
        let _b = c
            .open(&Holder::Developer(8, "1.2.3.4".into()), &l())
            .unwrap();
        assert_eq!(
            c.open(&Holder::Developer(9, "1.2.3.4".into()), &l()).err(),
            Some(Refused::Visitor)
        );
        assert_eq!(
            c.open(&Holder::Visitor("1.2.3.4".into()), &l()).err(),
            Some(Refused::Visitor),
            "keys and keyless share the address's places"
        );
        // A partner's server isn't counted by address.
        let p = Holder::Partner("murmuration".into());
        let ps: Vec<Conn> = (0..3).map(|_| c.open(&p, &l()).unwrap()).collect();
        assert_eq!(
            c.open(&p, &l()).err(),
            Some(Refused::Site),
            "the site is full first"
        );
        drop(ps);
        let _ps: Vec<Conn> = (0..3).map(|_| c.open(&p, &l()).unwrap()).collect();
    }

    #[test]
    fn the_site_cap_holds_for_everyone_but_the_owner() {
        let c = Conns::default();
        let all: Vec<Conn> = (0..5)
            .map(|i| {
                c.open(&Holder::Developer(i, format!("10.0.0.{i}")), &l())
                    .unwrap()
            })
            .collect();
        assert_eq!(c.open_now(), 5);
        assert_eq!(
            c.open(&Holder::Visitor("10.0.1.1".into()), &l()).err(),
            Some(Refused::Site)
        );
        assert_eq!(
            c.open(&Holder::Partner("x".into()), &l()).err(),
            Some(Refused::Site)
        );
        let owner = c
            .open(&Holder::Owner, &l())
            .expect("the owner is never refused");
        assert_eq!(c.open_now(), 6);
        drop(owner);
        drop(all);
        assert_eq!(c.open_now(), 0);
        assert!(c.lock().counts.is_empty(), "nothing left counted");
    }

    /// Callers without a key hold two thirds of the places at most, so a
    /// key always finds room; IPv6 streams count by /48 (TM-55).
    #[test]
    fn keys_keep_a_third_of_the_places_and_ipv6_counts_by_48() {
        let l = Limits {
            total: 9,
            per_ip: 3,
            per_key: 2,
            per_partner: 5,
        };
        assert_eq!(l.keyless(), 6);
        let c = Conns::default();
        let keyless: Vec<Conn> = (0..6)
            .map(|i| c.open(&Holder::Visitor(format!("10.0.0.{i}")), &l).unwrap())
            .collect();
        assert_eq!(
            c.open(&Holder::Visitor("10.0.9.9".into()), &l).err(),
            Some(Refused::Keyless)
        );
        let _k = c
            .open(&Holder::Developer(1, "10.0.9.9".into()), &l)
            .unwrap();
        let _p = c.open(&Holder::Partner("app".into()), &l).unwrap();
        drop(keyless);
        // Many /64s of one /48 are one address for streams.
        assert_eq!(stream_block("2001:db8:5:7::/64"), "2001:db8:5::/48");
        assert_eq!(stream_block("1.2.3.4"), "1.2.3.4");
        let held: Vec<Conn> = (0..3)
            .map(|i| {
                c.open(&Holder::Visitor(format!("2001:db8:5:{i}::/64")), &l)
                    .unwrap()
            })
            .collect();
        assert_eq!(
            c.open(&Holder::Visitor("2001:db8:5:99::/64".into()), &l)
                .err(),
            Some(Refused::Visitor)
        );
        assert!(
            c.open(&Holder::Visitor("2001:db8:6::/64".into()), &l)
                .is_ok()
        );
        drop(held);
    }

    #[test]
    fn refusals_read_plainly() {
        assert!(Refused::Visitor.words(&l()).contains("At most 2"));
        assert!(Refused::Site.words(&l()).contains("try again"));
    }
}
