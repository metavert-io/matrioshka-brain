//! The holder-only films ([`FILMS`], in the order the page shows them,
//! left to right): `$MB_DATA_DIR/community/vision.mp4` for
//! [`DEFAULT_FILM`] (the name it always had), `vision-<id>.mp4` for the
//! others, and each one's title card, `poster-<id>.jpg`. The owner uploads
//! them (`POST /api/community/vision?film=<id>[&kind=poster]`, streamed to
//! disk; a film at most 500 MB, a title card a JPEG of at most 5 MB);
//! holders get them through short-lived signed links: a wallet whose
//! holding plus stake reaches `community.min_hold_to_watch` gets a
//! 15-minute token (the wallet, the expiry and an HMAC of both), good for
//! any of the files; a file answers Range requests, never cached. Without
//! `film`, [`DEFAULT_FILM`] is meant (as before there were several).
//!
//! A film marked [`Film::public`] (the Proof of Foresight film, shown on its
//! public pages) is also served to anyone, without a link, at
//! `GET /api/community/films/{id}` (and `/poster`), cacheable for five
//! minutes; `GET /api/community/films` lists the public films and whether
//! each is uploaded. Holder-only films are never served there. The owner can
//! remove a film or its title card (`DELETE /api/community/vision?film=`).

use std::path::PathBuf;

use axum::body::Body;
use axum::http::{HeaderMap, HeaderValue, Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use chrono::{DateTime, Duration, TimeZone, Utc};
use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;

use super::Community;
use super::siws::{ct_eq, mac};
use crate::ServiceError;

pub const MAX_BYTES: u64 = 500 * 1024 * 1024;
pub const MAX_POSTER_BYTES: u64 = 5 * 1024 * 1024;
pub const LINK_MINUTES: i64 = 15;

/// A film holders may watch: its id (in links and uploads), title and the
/// line shown under it.
pub struct Film {
    pub id: &'static str,
    pub title: &'static str,
    pub note: &'static str,
    /// Anyone may watch it, without a link (`GET /api/community/films/{id}`).
    pub public: bool,
}

pub const FILMS: &[Film] = &[
    Film {
        id: "launch",
        title: "Matrioshka-brain: the launch film",
        note: "How the two-speed brain for Solana's long tail began.",
        public: false,
    },
    Film {
        id: "foresight",
        title: "What if the brain could predict the future?",
        note: "Matrioshka-brain × Predicant. A holder preview: please don't share it yet.",
        public: false,
    },
    Film {
        id: "narratives",
        title: "Narratives: from culture to the coins on Pump",
        note: "How the brain tracks what Pump's coins are about, and the people behind each narrative.",
        public: false,
    },
    Film {
        id: "pof",
        title: "Proof of Foresight: a new protocol",
        note: "What it is and how it works: forecasts sealed on Solana before their outcome, checked by anyone from public data.",
        public: true,
    },
];

/// The film meant when none is named: the one film there was before.
pub const DEFAULT_FILM: &str = "foresight";

/// What a request is for: the film itself or its title card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Film,
    Poster,
}

impl Kind {
    pub fn parse(s: Option<&str>) -> Option<Kind> {
        match s.map(str::trim).filter(|s| !s.is_empty()) {
            None | Some("film") => Some(Kind::Film),
            Some("poster") => Some(Kind::Poster),
            Some(_) => None,
        }
    }
}

/// The film `id` names ([`DEFAULT_FILM`] when none is given), if it is one.
pub fn film(id: Option<&str>) -> Option<&'static Film> {
    let id = id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_FILM);
    FILMS.iter().find(|f| f.id == id)
}

pub fn path(c: &Community, f: &Film, kind: Kind) -> PathBuf {
    let dir = c.cfg.data_dir.join("community");
    match kind {
        Kind::Film if f.id == DEFAULT_FILM => dir.join("vision.mp4"),
        Kind::Film => dir.join(format!("vision-{}.mp4", f.id)),
        Kind::Poster => dir.join(format!("poster-{}.jpg", f.id)),
    }
}

/// A film token for `wallet` valid until `expires` (unix seconds).
pub fn token(secret: &[u8], wallet: &str, expires: i64) -> Option<String> {
    let w: [u8; 32] = bs58::decode(wallet).into_vec().ok()?.try_into().ok()?;
    let mut msg = b"vision|".to_vec();
    msg.extend_from_slice(&w);
    msg.extend_from_slice(&expires.to_be_bytes());
    let mut t = w.to_vec();
    t.extend_from_slice(&expires.to_be_bytes());
    t.extend_from_slice(&mac(secret, &msg));
    Some(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(t))
}

/// The wallet a token was made for, if it is genuine and not expired.
pub fn check(secret: &[u8], t: &str, now: DateTime<Utc>) -> Option<String> {
    let b = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(t.trim())
        .ok()?;
    if b.len() != 72 {
        return None;
    }
    let (w, rest) = b.split_at(32);
    let (exp, sig) = rest.split_at(8);
    let mut msg = b"vision|".to_vec();
    msg.extend_from_slice(w);
    msg.extend_from_slice(exp);
    if !ct_eq(&mac(secret, &msg), sig) {
        return None;
    }
    let expires = i64::from_be_bytes(exp.try_into().ok()?);
    (now.timestamp() < expires).then(|| bs58::encode(w).into_string())
}

/// `GET /api/community/vision/link` for a wallet allowed to watch.
pub fn link(c: &Community, wallet: &str) -> Result<Value, ServiceError> {
    let expires = c.now() + Duration::minutes(LINK_MINUTES);
    let t = token(&c.cfg.secret, wallet, expires.timestamp())
        .ok_or_else(|| ServiceError::BadRequest("not a wallet".into()))?;
    // Public films are for everyone (GET /api/community/films), never presented as a holder preview.
    let films: Vec<Value> = FILMS
        .iter()
        .filter(|f| !f.public)
        .map(|f| {
            let poster = path(c, f, Kind::Poster)
                .is_file()
                .then(|| format!("/api/community/vision/file?film={}&kind=poster&t={t}", f.id));
            json!({
                "id": f.id, "title": f.title, "note": f.note,
                "url": format!("/api/community/vision/file?film={}&t={t}", f.id),
                "available": path(c, f, Kind::Film).is_file(),
                "poster": poster,
            })
        })
        .collect();
    let first = film(None).expect("the default film is listed");
    Ok(json!({
        // The default film, as before there were several.
        "url": format!("/api/community/vision/file?t={t}"),
        "expires_at": Utc.timestamp_opt(expires.timestamp(), 0).single(),
        "available": path(c, first, Kind::Film).is_file(),
        "films": films,
    }))
}

/// `GET /api/community/vision/file?film=&kind=&t=`: a film with Range
/// support, or its title card.
pub async fn file(
    c: &Community,
    id: Option<&str>,
    kind: Option<&str>,
    t: Option<&str>,
    h: &HeaderMap,
) -> Response {
    let refused =
        |code: StatusCode, m: &str| (code, axum::Json(json!({"error": m}))).into_response();
    if t.and_then(|t| check(&c.cfg.secret, t, c.now())).is_none() {
        return refused(
            StatusCode::FORBIDDEN,
            "this film link is not valid or has expired; ask for a new one",
        );
    }
    let (Some(f), Some(kind)) = (film(id), Kind::parse(kind)) else {
        return refused(StatusCode::NOT_FOUND, "no such film");
    };
    serve(c, f, kind, h, "private, no-store").await
}

/// `GET /api/community/films/{id}[/poster]`: a public film (or its title
/// card) for anyone, with Range support; a holder-only film is never
/// served here (404, as if there were none).
pub async fn public_file(
    c: &Community,
    gate: &FilmGate,
    ip: &str,
    id: &str,
    kind: Kind,
    h: &HeaderMap,
) -> Response {
    let Some(f) = FILMS.iter().find(|f| f.id == id && f.public) else {
        return (
            StatusCode::NOT_FOUND,
            axum::Json(json!({"error": "no such film"})),
        )
            .into_response();
    };
    // Anyone may watch, but one visitor can't pull the film without end
    // (FILM_BYTES_PER_HOUR, counted from what each request asks for).
    let len = std::fs::metadata(path(c, f, kind))
        .map(|m| m.len())
        .unwrap_or(0);
    if let Err(wait) = gate.admit(ip, wanted(h, len), std::time::Instant::now()) {
        let mut r = (
            StatusCode::TOO_MANY_REQUESTS,
            axum::Json(json!({"error": "too much of the film from one visitor this hour; try again later"})),
        )
            .into_response();
        if let Ok(v) = HeaderValue::from_str(&wait.as_secs().max(1).to_string()) {
            r.headers_mut().insert(header::RETRY_AFTER, v);
        }
        return r;
    }
    serve(c, f, kind, h, "public, max-age=300").await
}

/// How much of the public films one visitor may be sent in an hour: about
/// twenty full plays of a 100 MB film.
pub const FILM_BYTES_PER_HOUR: u64 = 2 * 1024 * 1024 * 1024;
const FILM_WINDOW: std::time::Duration = std::time::Duration::from_secs(3600);
const FILM_VISITORS: usize = 100_000;

/// Each visitor's bytes of public film in the current hour (one per router).
#[derive(Default)]
pub struct FilmGate {
    used: std::sync::Mutex<std::collections::HashMap<u64, (std::time::Instant, u64)>>,
    keys: std::collections::hash_map::RandomState,
}

impl FilmGate {
    /// Counts `bytes` for the visitor at `ip`; `Err(wait)` past [`FILM_BYTES_PER_HOUR`].
    pub fn admit(
        &self,
        ip: &str,
        bytes: u64,
        now: std::time::Instant,
    ) -> Result<(), std::time::Duration> {
        use std::hash::BuildHasher as _;
        let key = self.keys.hash_one(ip);
        let mut m = self.used.lock().unwrap_or_else(|e| e.into_inner());
        if m.len() >= FILM_VISITORS {
            m.retain(|_, (from, _)| now.saturating_duration_since(*from) < FILM_WINDOW);
            if m.len() >= FILM_VISITORS && !m.contains_key(&key) {
                return Err(FILM_WINDOW);
            }
        }
        let e = m.entry(key).or_insert((now, 0));
        if now.saturating_duration_since(e.0) >= FILM_WINDOW {
            *e = (now, 0);
        }
        if e.1 > 0 && e.1.saturating_add(bytes) > FILM_BYTES_PER_HOUR {
            return Err(FILM_WINDOW.saturating_sub(now.saturating_duration_since(e.0)));
        }
        e.1 = e.1.saturating_add(bytes);
        Ok(())
    }
}

/// The bytes a request asks for: its first range (`bytes=a-b`, `a-`,
/// `-n`), else the whole file.
fn wanted(h: &HeaderMap, len: u64) -> u64 {
    let Some(spec) = h
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().strip_prefix("bytes="))
        .and_then(|v| v.split(',').next())
    else {
        return len;
    };
    let (a, b) = spec.split_once('-').unwrap_or((spec, ""));
    match (a.trim().parse::<u64>().ok(), b.trim().parse::<u64>().ok()) {
        (Some(a), Some(b)) if b >= a => (b - a + 1).min(len.saturating_sub(a)),
        (Some(a), None) => len.saturating_sub(a),
        (None, Some(n)) => n.min(len),
        _ => len,
    }
}

/// `GET /api/community/films`: the public films, each with where to play it
/// and whether it has been uploaded yet.
pub fn public_films(c: &Community) -> Value {
    let films: Vec<Value> = FILMS
        .iter()
        .filter(|f| f.public)
        .map(|f| {
            // Each upload's own address (its modification time), so a
            // replaced film is never mixed with cached pieces of the last.
            let v = |k: Kind| {
                std::fs::metadata(path(c, f, k))
                    .ok()
                    .filter(|m| m.is_file())
                    .map(|m| {
                        m.modified()
                            .ok()
                            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                            .map_or(0, |d| d.as_secs())
                    })
            };
            json!({
                "id": f.id, "title": f.title, "note": f.note,
                "available": v(Kind::Film).is_some(),
                "url": format!("/api/community/films/{}?v={}", f.id, v(Kind::Film).unwrap_or(0)),
                "poster": v(Kind::Poster).map(|t| format!("/api/community/films/{}/poster?v={t}", f.id)),
            })
        })
        .collect();
    json!({ "films": films })
}

/// The file of `f` (`kind`), with Range support, under `cache`.
async fn serve(
    c: &Community,
    f: &Film,
    kind: Kind,
    h: &HeaderMap,
    cache: &'static str,
) -> Response {
    let refused =
        |code: StatusCode, m: &str| (code, axum::Json(json!({"error": m}))).into_response();
    let p = path(c, f, kind);
    if !p.is_file() {
        return refused(StatusCode::NOT_FOUND, "no film has been uploaded yet");
    }
    let mut req = Request::builder().method("GET").uri("/file");
    if let Some(r) = h.get(header::RANGE) {
        req = req.header(header::RANGE, r);
    }
    let Ok(req) = req.body(Body::empty()) else {
        return refused(StatusCode::BAD_REQUEST, "bad request");
    };
    // Content type from the extension: video/mp4 or image/jpeg.
    let served = tower_http::services::ServeFile::new(&p)
        .ignore_multi_range_requests(true)
        .try_call(req)
        .await;
    let mut resp = match served {
        Ok(r) => r.map(Body::new).into_response(),
        Err(e) => {
            tracing::warn!(error = %e, "community: serving the film failed");
            return refused(
                StatusCode::INTERNAL_SERVER_ERROR,
                "the film couldn't be read",
            );
        }
    };
    // Only a film (or part of one) is cacheable: an error (404, 416) never is.
    let ok = resp.status().is_success();
    let hs = resp.headers_mut();
    hs.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(if ok { cache } else { "no-store" }),
    );
    hs.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&format!(
            "inline; filename=\"{}.{}\"",
            f.id,
            if kind == Kind::Poster { "jpg" } else { "mp4" }
        ))
        .unwrap_or_else(|_| HeaderValue::from_static("inline")),
    );
    hs.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    resp
}

/// `DELETE /api/community/vision?film=&kind=` (owner): the film (or its
/// title card) is removed; the page then hides it. `removed` says whether
/// there was one.
pub async fn remove(
    c: &Community,
    id: Option<&str>,
    kind: Option<&str>,
) -> Result<Value, ServiceError> {
    // Removing never falls back to the default film: the film is named.
    let ids: Vec<&str> = FILMS.iter().map(|f| f.id).collect();
    let f = id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|id| FILMS.iter().find(|f| f.id == id))
        .ok_or_else(|| {
            ServiceError::BadRequest(format!("film: name it, one of {}", ids.join(", ")))
        })?;
    let kind =
        Kind::parse(kind).ok_or_else(|| ServiceError::BadRequest("kind: film or poster".into()))?;
    let removed = match tokio::fs::remove_file(path(c, f, kind)).await {
        Ok(()) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(ServiceError::Internal(e.into())),
    };
    let kind = if kind == Kind::Poster {
        "poster"
    } else {
        "film"
    };
    Ok(json!({"removed": removed, "film": f.id, "kind": kind}))
}

/// `POST /api/community/vision` (owner): the request body becomes the film
/// (or its title card, a JPEG), written to a `.part` file and moved into
/// place when complete.
pub async fn upload(
    c: &Community,
    id: Option<&str>,
    kind: Option<&str>,
    body: Body,
) -> Result<Value, ServiceError> {
    let f = film(id).ok_or_else(|| {
        let ids: Vec<&str> = FILMS.iter().map(|f| f.id).collect();
        ServiceError::BadRequest(format!("film: one of {}", ids.join(", ")))
    })?;
    let kind =
        Kind::parse(kind).ok_or_else(|| ServiceError::BadRequest("kind: film or poster".into()))?;
    let (max, what) = match kind {
        Kind::Film => (MAX_BYTES, "the film is over 500 MB"),
        Kind::Poster => (MAX_POSTER_BYTES, "the title card is over 5 MB"),
    };
    let p = path(c, f, kind);
    let dir = p.parent().expect("a parent").to_path_buf();
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| ServiceError::Internal(e.into()))?;
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("film.mp4");
    let part = dir.join(format!("{name}.{}.part", rand::random::<u64>()));
    let res = async {
        let mut f = tokio::fs::File::create(&part)
            .await
            .map_err(|e| ServiceError::Internal(e.into()))?;
        let mut n: u64 = 0;
        let mut head: Vec<u8> = vec![];
        let mut stream = body.into_data_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk
                .map_err(|e| ServiceError::BadRequest(format!("the upload broke off: {e}")))?;
            n += chunk.len() as u64;
            if n > max {
                return Err(ServiceError::BadRequest(what.into()));
            }
            if head.len() < 3 {
                head.extend(chunk.iter().take(3 - head.len()));
            }
            f.write_all(&chunk)
                .await
                .map_err(|e| ServiceError::Internal(e.into()))?;
        }
        if n == 0 {
            return Err(ServiceError::BadRequest("the upload was empty".into()));
        }
        if kind == Kind::Poster && head != [0xFF, 0xD8, 0xFF] {
            return Err(ServiceError::BadRequest(
                "the title card must be a JPEG".into(),
            ));
        }
        f.sync_all()
            .await
            .map_err(|e| ServiceError::Internal(e.into()))?;
        tokio::fs::rename(&part, &p)
            .await
            .map_err(|e| ServiceError::Internal(e.into()))?;
        Ok(n)
    }
    .await;
    if res.is_err() {
        let _ = tokio::fs::remove_file(&part).await;
    }
    let kind = if kind == Kind::Poster {
        "poster"
    } else {
        "film"
    };
    Ok(json!({"stored": true, "film": f.id, "kind": kind, "bytes": res?}))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One visitor gets about twenty full plays an hour, counted from what
    /// each request asks for; another visitor is counted apart, and the
    /// hour starts again (review F3).
    #[test]
    fn the_public_film_has_a_byte_budget_per_visitor() {
        let g = FilmGate::default();
        let t0 = std::time::Instant::now();
        let film = 100 * 1024 * 1024;
        let mut plays = 0;
        while g.admit("1.2.3.4", film, t0).is_ok() {
            plays += 1;
            assert!(plays < 100);
        }
        assert_eq!(plays, (FILM_BYTES_PER_HOUR / film) as usize);
        assert!(g.admit("5.6.7.8", film, t0).is_ok(), "another visitor");
        assert!(
            g.admit("1.2.3.4", film, t0 + FILM_WINDOW).is_ok(),
            "a new hour"
        );
        // What a request asks for: its first range, else the whole file.
        let h = |r: &str| {
            let mut h = HeaderMap::new();
            h.insert(header::RANGE, HeaderValue::from_str(r).unwrap());
            h
        };
        assert_eq!(wanted(&HeaderMap::new(), 1000), 1000);
        assert_eq!(wanted(&h("bytes=0-99"), 1000), 100);
        assert_eq!(wanted(&h("bytes=900-"), 1000), 100);
        assert_eq!(wanted(&h("bytes=-50"), 1000), 50);
        assert_eq!(wanted(&h("bytes=0-99999"), 1000), 1000);
        assert_eq!(wanted(&h("junk"), 1000), 1000);
    }

    #[test]
    fn tokens_check() {
        let s = b"0123456789abcdef0123456789abcdef";
        let w = "G4cTukYjX485ryFmabFRAJDXyoDiMQ2HvG4QDjchs1Rh";
        let now = Utc.with_ymd_and_hms(2026, 12, 16, 6, 0, 0).unwrap();
        let t = token(s, w, now.timestamp() + 900).unwrap();
        assert_eq!(check(s, &t, now).as_deref(), Some(w));
        assert_eq!(check(s, &t, now + Duration::minutes(15)), None, "expired");
        assert_eq!(check(b"another secret, 32 bytes long!!!", &t, now), None);
        // A changed expiry or wallet breaks the HMAC.
        let mut b = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(&t)
            .unwrap();
        b[39] ^= 1;
        let forged = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&b);
        assert_eq!(check(s, &forged, now), None);
        assert_eq!(check(s, "garbage", now), None);
    }
}
