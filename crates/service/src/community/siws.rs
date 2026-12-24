//! Sign in with Solana: the server builds a plain-text message with a
//! single-use nonce, the holder's wallet signs it (a message, never a
//! transaction), the server checks the ed25519 signature over the exact
//! bytes and opens a session. The cookie (`mbc_session`) carries 32 random
//! bytes; only their HMAC is stored. Every cookie-authenticated POST must
//! send JSON and an allowed Origin (`https://` and any of the site's names,
//! `site.rs`; any localhost origin when the main name is localhost). A copy
//! with no token has no sign-in (`access.rs`).
//!
//! Signing in is also the holder's agreement to the Terms of Service: the
//! message ends its statement (the line before the URI line) with
//! [`TERMS_LINE`], a login whose stored message lacks it is refused, and
//! each login records the agreement (the exact message, its SHA-256 and the
//! signature) with its session, in one transaction.

use axum::http::HeaderMap;
use base64::Engine as _;
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use hmac::{Hmac, Mac};
use mb_store::community as store;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{Community, access, is_address};
use crate::{Service, ServiceError};

pub const COOKIE: &str = "mbc_session";
/// The browser that asks for a sign-in request: 32 random bytes, set with
/// the first request and sent back with the next (only their HMAC is kept,
/// with each request it asked for).
pub const REQUESTER_COOKIE: &str = "mbc_signin";
pub const NONCE_MINUTES: i64 = 10;
pub const SESSION_DAYS: i64 = 7;
/// Sign-in requests waiting to be signed at most, in all (each lives ten
/// minutes; used ones don't count).
pub const MAX_LIVE_NONCES: i64 = 20_000;
/// Waiting sign-in requests one browser keeps for one wallet: its new one
/// replaces its oldest. Other browsers' requests (anyone may ask for any
/// wallet) never replace it.
pub const NONCES_PER_BROWSER: i64 = 5;

/// The Terms of Service a holder agrees to by signing in.
pub const TERMS_URL: &str = "https://metavert.io/terms-of-service";
/// The sentence every sign-in message carries, naming [`TERMS_URL`].
pub const TERMS_LINE: &str =
    "By signing in, I agree to the Terms of Service at https://metavert.io/terms-of-service.";

/// The message a wallet signs (exact; the contract fixes it). The Terms
/// sentence ends the statement, so the message keeps Sign in with Solana's
/// form (one statement line, then a blank line and the URI).
pub fn message(
    domain: &str,
    wallet: &str,
    nonce: &str,
    issued: DateTime<Utc>,
    expires: DateTime<Utc>,
) -> String {
    format!(
        "{domain} wants you to sign in with your Solana account:\n{wallet}\n\n\
         Sign in to vote on Matrioshka's research agenda. This is not a transaction and costs nothing. {TERMS_LINE}\n\n\
         URI: https://{domain}\nNonce: {nonce}\nIssued At: {}\nExpiration Time: {}",
        issued.to_rfc3339_opts(SecondsFormat::Secs, true),
        expires.to_rfc3339_opts(SecondsFormat::Secs, true),
    )
}

/// Whether `signature` (base58, 64 bytes) is `wallet`'s ed25519 signature
/// of `message`'s exact bytes.
pub fn verify(wallet: &str, message: &[u8], signature: &str) -> bool {
    let Ok(pk) = bs58::decode(wallet).into_vec() else {
        return false;
    };
    let Ok(sig) = bs58::decode(signature.trim()).into_vec() else {
        return false;
    };
    if pk.len() != 32 {
        return false;
    }
    solana_signature::Signature::try_from(sig).is_ok_and(|s| s.verify(&pk, message))
}

/// HMAC-SHA256 of `data` under the edition's secret.
pub(crate) fn mac(secret: &[u8], data: &[u8]) -> [u8; 32] {
    let mut m = <Hmac<Sha256> as Mac>::new_from_slice(secret).expect("any key length");
    m.update(data);
    m.finalize().into_bytes().into()
}

/// Constant-time equality.
pub(crate) fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Whether an Origin is this site: `https://<domain>`, or, when the
/// domain is localhost, any `http(s)://localhost` or `127.0.0.1` origin.
pub fn origin_allowed(domain: &str, origin: &str) -> bool {
    let origin = origin.trim().trim_end_matches('/');
    if origin.eq_ignore_ascii_case(&format!("https://{domain}")) {
        return true;
    }
    let host = |d: &str| d.split(':').next().unwrap_or("").to_ascii_lowercase();
    let local = |h: &str| h == "localhost" || h == "127.0.0.1";
    if !local(&host(domain)) {
        return false;
    }
    let Some(rest) = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
    else {
        return false;
    };
    let (h, port) = match rest.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (rest, None),
    };
    local(&h.to_ascii_lowercase()) && port.is_none_or(|p| p.parse::<u16>().is_ok())
}

/// The checks every cookie-authenticated POST passes: JSON, and an allowed
/// Origin (403 otherwise).
pub fn check_post(c: &Community, h: &HeaderMap) -> Result<(), ServiceError> {
    let json = h
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/json"));
    if !json {
        return Err(ServiceError::Scope(
            "send JSON (Content-Type: application/json)".into(),
        ));
    }
    let ok = h
        .get("origin")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|o| c.site.origin_allowed(o));
    // An own copy: open to this request, or it carries the owner's token
    // (checked where the caller is asked for), which another site's page
    // can't send.
    if !c.has_token() {
        return if access::is_open(c, h) || super::dev::bearer(h).is_some() {
            check_owner_origin(c, h)
        } else {
            Err(access::owners_only())
        };
    }
    if !ok {
        return Err(ServiceError::Scope(format!(
            "requests must come from {}",
            c.site.origin()
        )));
    }
    Ok(())
}

/// The owner's POSTs carry the owner token, not a cookie; an Origin, when
/// sent, must still be this site's.
pub fn check_owner_origin(c: &Community, h: &HeaderMap) -> Result<(), ServiceError> {
    match h.get("origin").and_then(|v| v.to_str().ok()) {
        Some(o) if !c.site.origin_allowed(o) && !access::is_open(c, h) => Err(ServiceError::Scope(
            format!("requests must come from {}", c.site.origin()),
        )),
        _ => Ok(()),
    }
}

/// The session cookie's token, if sent.
pub fn cookie_token(h: &HeaderMap) -> Option<Vec<u8>> {
    cookie_bytes(h, COOKIE)
}

/// A cookie of 32 random bytes (base64url), if sent.
fn cookie_bytes(h: &HeaderMap, name: &str) -> Option<Vec<u8>> {
    h.get_all("cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|kv| kv.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .and_then(|(_, v)| {
            base64::engine::general_purpose::URL_SAFE_NO_PAD
                .decode(v.trim())
                .ok()
        })
        .filter(|t| t.len() == 32)
}

/// The browser asking for a sign-in request: its [`REQUESTER_COOKIE`]
/// (a new one when it sent none), as the HMAC kept with the request, and
/// the Set-Cookie value that keeps it for [`NONCE_MINUTES`] more.
pub fn requester(c: &Community, h: &HeaderMap) -> ([u8; 32], String) {
    let token =
        cookie_bytes(h, REQUESTER_COOKIE).unwrap_or_else(|| rand::random::<[u8; 32]>().to_vec());
    let mut data = b"sign-in requester:".to_vec();
    data.extend_from_slice(&token);
    let cookie = format!(
        "{REQUESTER_COOKIE}={}; Path=/api/community; Max-Age={}; HttpOnly; Secure; SameSite=Strict",
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&token),
        NONCE_MINUTES * 60
    );
    (mac(&c.cfg.secret, &data), cookie)
}

/// The wallet of the request's session, if it has a live one. An own copy
/// has no sign-in: its owner ([`access::is_owner`]) is [`access::OWNER`],
/// anyone else no one.
pub async fn session(svc: &Service, c: &Community, h: &HeaderMap) -> Option<String> {
    if !c.has_token() {
        return access::is_owner(svc, c, h).then(|| access::OWNER.to_string());
    }
    let token = cookie_token(h)?;
    let hash = mac(&c.cfg.secret, &token);
    store::session_wallet(&svc.store.pg, &hash, c.now())
        .await
        .ok()
        .flatten()
}

/// The wallet of the request's session, or 401.
pub async fn require_session(
    svc: &Service,
    c: &Community,
    h: &HeaderMap,
) -> Result<String, ServiceError> {
    session(svc, c, h).await.ok_or_else(|| {
        if c.has_token() {
            ServiceError::BadToken("sign in with your wallet first".into())
        } else {
            access::owners_only()
        }
    })
}

/// The MATRIOSHKA `wallet` holds plus what it has staked in the verified
/// pools (whole tokens), read live and reused for `wallet_ttl`: the count
/// every holder-only feature compares with its minimum (the holder films
/// with `community.min_hold_to_watch`, Wallet Forensics with
/// `community.wallets.min_hold`). A chain that can't be read is a
/// `Conflict` in words for the holder.
pub async fn held_and_staked(
    svc: &Service,
    c: &Community,
    wallet: &str,
) -> Result<f64, ServiceError> {
    let st = crate::settings::load(&svc.store.pg).await?;
    let p = super::Params::from_settings(&st);
    let v = c.wallet_view(wallet, &p).await.map_err(|e| {
        tracing::warn!(error = %e, "community: reading a wallet failed");
        ServiceError::Conflict("The chain couldn't be read just now; try again shortly.".into())
    })?;
    Ok(v.holding + v.staked)
}

/// `GET /api/community/nonce?wallet=`: a nonce and the message to sign,
/// and the Set-Cookie value naming the browser that asked ([`requester`]).
/// Anyone may ask for any wallet, so the writes are bounded three ways: per
/// visitor (`ip`, [`super::relay::SIGN_IN_PER_VISITOR`] in ten minutes),
/// per wallet and browser (its newest [`NONCES_PER_BROWSER`]: a browser's
/// new request replaces only its own oldest, never one another browser
/// asked for, so no one can push a wallet's request out while its holder
/// signs it) and in all ([`MAX_LIVE_NONCES`]); one visitor can't use up
/// everyone's sign-ins. The login doesn't need the cookie: the signature
/// proves the wallet; the cookie only says whose requests replace whose.
pub async fn nonce(
    svc: &Service,
    c: &Community,
    wallet: &str,
    ip: &str,
    h: &HeaderMap,
) -> Result<(Value, String), ServiceError> {
    if !c.has_token() {
        return Err(ServiceError::NotFound(
            "there is no wallet sign-in on this copy of the brain".into(),
        ));
    }
    let wallet = wallet.trim();
    if !is_address(wallet) {
        return Err(ServiceError::BadRequest(
            "wallet must be a Solana address".into(),
        ));
    }
    if let Err(wait) = c.relay_limit.allow_sign_in(ip, std::time::Instant::now()) {
        let minutes = wait.as_secs().div_ceil(60).max(1);
        return Err(ServiceError::OverBudget(format!(
            "Too many sign-in requests from here; try again in {minutes} minute{}.",
            if minutes == 1 { "" } else { "s" }
        )));
    }
    let issued = c.now();
    let bytes: [u8; 16] = rand::random();
    let nonce = bs58::encode(bytes).into_string();
    let expires = issued + Duration::minutes(NONCE_MINUTES);
    // Wallets check that the message names the address the page is on.
    let msg = message(c.site.name_for(h), wallet, &nonce, issued, expires);
    let (requester, cookie) = requester(c, h);
    let issued_ok = store::issue_nonce(
        &svc.store.pg,
        &store::NonceRequest {
            nonce: &nonce,
            wallet,
            requester: &requester,
            message: &msg,
            issued_at: issued,
            expires_at: expires,
        },
        NONCES_PER_BROWSER,
        MAX_LIVE_NONCES,
    )
    .await?;
    if !issued_ok {
        return Err(ServiceError::OverBudget(
            "Too many sign-in requests right now; try again in a few minutes.".into(),
        ));
    }
    Ok((
        json!({ "nonce": nonce, "message": msg, "expires_at": expires }),
        cookie,
    ))
}

/// `POST /api/community/login {wallet, signature, nonce}`: checks the
/// signature over the stored message, uses the nonce up, opens a session.
/// Returns the body and the Set-Cookie value.
pub async fn login(
    svc: &Service,
    c: &Community,
    wallet: &str,
    signature: &str,
    nonce: &str,
) -> Result<(Value, String), ServiceError> {
    let refused = |m: &str| ServiceError::BadToken(m.into());
    let now = c.now();
    let (owner, msg, expires_at, used_at) = store::nonce(&svc.store.pg, nonce)
        .await?
        .ok_or_else(|| refused("unknown sign-in request; ask for a new one"))?;
    if owner != wallet {
        return Err(refused("this sign-in request is for another wallet"));
    }
    if used_at.is_some() || expires_at <= now {
        return Err(refused(
            "this sign-in request was used or has expired; ask for a new one",
        ));
    }
    // A request issued before the Terms line existed records no agreement.
    if !msg.contains(TERMS_LINE) {
        return Err(refused(
            "this sign-in request doesn't include the Terms of Service; ask for a new one",
        ));
    }
    if !verify(wallet, msg.as_bytes(), signature) {
        return Err(refused(
            "the signature doesn't match the message and wallet",
        ));
    }
    if !store::use_nonce(&svc.store.pg, nonce, wallet, now).await? {
        return Err(refused(
            "this sign-in request was used or has expired; ask for a new one",
        ));
    }
    let token: [u8; 32] = rand::random();
    let expires = now + Duration::days(SESSION_DAYS);
    let digest: [u8; 32] = Sha256::digest(msg.as_bytes()).into();
    let acceptance = store::TermsAcceptance {
        wallet: wallet.to_string(),
        terms_url: TERMS_URL.to_string(),
        accepted_at: now,
        message_sha256: digest.iter().map(|b| format!("{b:02x}")).collect(),
        message: msg,
        signature: signature.trim().to_string(),
        nonce: nonce.to_string(),
    };
    store::open_session(
        &svc.store.pg,
        &mac(&c.cfg.secret, &token),
        expires,
        &acceptance,
    )
    .await?;
    let cookie = format!(
        "{COOKIE}={}; Path=/api/community; Max-Age={}; HttpOnly; Secure; SameSite=Strict",
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(token),
        SESSION_DAYS * 86_400
    );
    Ok((json!({ "wallet": wallet, "expires_at": expires }), cookie))
}

/// `POST /api/community/logout`: ends the session (if any) and clears the
/// cookie.
pub async fn logout(svc: &Service, c: &Community, h: &HeaderMap) -> Result<String, ServiceError> {
    if let Some(token) = cookie_token(h) {
        store::revoke_session(&svc.store.pg, &mac(&c.cfg.secret, &token), c.now()).await?;
    }
    Ok(format!(
        "{COOKIE}=; Path=/api/community; Max-Age=0; HttpOnly; Secure; SameSite=Strict"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn the_message_is_exact() {
        let t = Utc.with_ymd_and_hms(2026, 12, 16, 6, 0, 0).unwrap();
        let m = message(
            "pump-matrioshka.metavert.io",
            "G4cTukYjX485ryFmabFRAJDXyoDiMQ2HvG4QDjchs1Rh",
            "abc",
            t,
            t + Duration::minutes(10),
        );
        assert_eq!(
            m,
            "pump-matrioshka.metavert.io wants you to sign in with your Solana account:\n\
             G4cTukYjX485ryFmabFRAJDXyoDiMQ2HvG4QDjchs1Rh\n\n\
             Sign in to vote on Matrioshka's research agenda. This is not a transaction and costs nothing. \
             By signing in, I agree to the Terms of Service at https://metavert.io/terms-of-service.\n\n\
             URI: https://pump-matrioshka.metavert.io\nNonce: abc\n\
             Issued At: 2026-12-16T06:00:00Z\nExpiration Time: 2026-12-16T06:10:00Z"
        );
        assert!(TERMS_LINE.contains(TERMS_URL));
        // The line before the URI line ends with the Terms sentence.
        let lines: Vec<&str> = m.lines().collect();
        let uri = lines.iter().position(|l| l.starts_with("URI: ")).unwrap();
        assert!(lines[uri - 2].ends_with(TERMS_LINE), "{m}");
    }

    #[test]
    fn origins() {
        let d = "pump-matrioshka.metavert.io";
        assert!(origin_allowed(d, "https://pump-matrioshka.metavert.io"));
        assert!(origin_allowed(d, "https://pump-matrioshka.metavert.io/"));
        assert!(!origin_allowed(d, "http://pump-matrioshka.metavert.io"));
        assert!(!origin_allowed(d, "https://evil.example"));
        assert!(!origin_allowed(
            d,
            "https://pump-matrioshka.metavert.io.evil.example"
        ));
        assert!(
            !origin_allowed(d, "http://localhost:4360"),
            "not in production"
        );
        assert!(!origin_allowed(d, "null"));
        let l = "localhost:4361";
        assert!(origin_allowed(l, "http://localhost:4360"));
        assert!(origin_allowed(l, "http://127.0.0.1:4361"));
        assert!(origin_allowed(l, "https://localhost:4361"));
        assert!(!origin_allowed(l, "http://localhost.evil.example"));
        assert!(!origin_allowed(l, "http://evil.example"));
        assert!(!origin_allowed(l, "http://localhost:99999"));
    }

    #[test]
    fn cookies_parse() {
        let mut h = HeaderMap::new();
        let token = [7u8; 32];
        let v = format!(
            "a=b; {COOKIE}={}; c=d",
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(token)
        );
        h.insert("cookie", v.parse().unwrap());
        assert_eq!(cookie_token(&h), Some(token.to_vec()));
        let mut h = HeaderMap::new();
        h.insert("cookie", format!("{COOKIE}=short").parse().unwrap());
        assert_eq!(cookie_token(&h), None);
    }
}
