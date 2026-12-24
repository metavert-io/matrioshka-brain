//! The Founder Badge: a non-transferable Token-2022 badge a signed-in
//! holder claims by sending `MB_COMMUNITY_BADGE_PRICE` of the community's
//! token to the site's treasury. It gives no votes, rewards or rights. It
//! is on only where a token and a badge mint are both configured, and its
//! name, symbol, metadata URI, picture, price and supply all come from the
//! settings ([`BadgeMeta`]): none has a default.
//!
//! The badge is one Token-2022 mint (`MB_COMMUNITY_BADGE_MINT`): decimals 0,
//! the NonTransferable extension, a MetadataPointer at itself and its
//! TokenMetadata (name, symbol, URI: [`BadgeMeta`]); no
//! freeze authority; the metadata's update authority is the treasury; the
//! mint authority is the badge key (`MB_COMMUNITY_BADGE_KEY`), a server key
//! apart from the treasury's, which holds no SOL and signs nothing but
//! claims (and the mint's creation, `examples/create_badge_mint.rs`).
//!
//! A claim is one v0 transaction the brain builds and signs with the badge
//! key; the holder's wallet is its fee payer, signs it and sends it. In
//! order: a compute-unit limit and price, `TransferChecked` of the price
//! from the holder's MATRIOSHKA account to the treasury's, the Associated
//! Token program's `Create` of the holder's badge account, `MintToChecked`
//! of one badge into it. The badge key's signature covers the whole
//! message, so the payment and the badge can't be separated, and `Create`
//! (not `CreateIdempotent`) fails a second claim from the same wallet with
//! its payment. Anyone may open anyone's token account, so when the
//! holder's badge account already exists (opened by someone else, or the
//! holder burned the badge) the claim first closes it (`CloseAccount`,
//! which fails unless it is empty; its rent goes back to the holder) and
//! then opens it again: the chain itself refuses a second badge either way.
//!
//! A landed claim is recorded (migration 9002) when the page reports its
//! signature (`POST /badge/sent`) or when the reconcile pass finds it among
//! the mint's transactions (`getSignaturesForAddress`, at most every
//! [`RECONCILE_EVERY`], started by `GET /badge`). Either way it is checked
//! the same: landed without error, carries the badge key's valid signature
//! (verified here over the message rebuilt from `getTransaction`), its fee
//! payer is the wallet, and it mints one badge of our mint into that
//! wallet's badge account. Founders are numbered by (slot, signature).
//!
//! The supply is capped (`MB_COMMUNITY_BADGE_SUPPLY`).
//! Token-2022 has no maximum supply, but every mint needs the badge key's
//! signature and only the brain holds it (one process: the app runs on one
//! machine with its own database), so the brain enforces the cap:
//! under one lock it signs a claim only while the badges claimed (recorded,
//! or minted on chain if more) plus the live holds of other wallets are
//! under the supply, and it records a hold for this wallet first (migration
//! 9003). A hold lasts [`HOLD`], well past the claim's blockhash; a wallet's
//! newer claim replaces its hold, as only one of its claims can land. Once
//! the supply is reached, `examples/close_badge_minting.rs` removes the mint
//! authority, so no badge can ever be minted again.
//!
//! Keys are never logged or put in errors; the RPC's URL neither.

use std::collections::{HashMap, HashSet};
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::anyhow;
use chrono::{DateTime, TimeZone, Utc};
use mb_chain::programs::{
    ATA_PROGRAM_ID, SYSTEM_PROGRAM_ID, TOKEN_2022_PROGRAM_ID, ata, set_compute_unit_limit,
    set_compute_unit_price,
};
use mb_chain::{AccountMeta, Address, Hash, Instruction, Signature, VersionedTransaction};
use mb_store::Store;
use mb_store::community as store;
use mb_types::MAX_TX_VERSION;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use solana_keypair::Keypair;
use solana_message::{VersionedMessage, v0};
use solana_signer::Signer;

use super::stakes::{QUICK, mint_decimals};
use super::{Community, TOKEN_2022, is_address, short_wallet};
use crate::{Service, ServiceError};

/// How long a signed claim holds its wallet's place under the supply: past
/// its blockhash's last valid height (about 60 to 90 seconds) with room.
pub const HOLD: Duration = Duration::from_secs(300);
/// A claim's compute-unit limit (LiteSVM measures about 24,000, a little
/// more when the badge account is closed first; `community_badge_svm`
/// keeps both under this).
pub const CLAIM_CU_LIMIT: u32 = 80_000;
/// Micro-lamports per compute unit: 0.000004 SOL at the limit.
pub const CLAIM_CU_PRICE: u64 = 50_000;
/// The mint's creation: its compute-unit limit (measured well under it).
pub const CREATE_CU_LIMIT: u32 = 60_000;
/// How often `GET /badge` may start a reconcile pass.
pub const RECONCILE_EVERY: Duration = Duration::from_secs(120);
/// Passes in a row that stop at a listed transaction the RPC can't return
/// yet (it hasn't indexed it) before one passes over it, logged. Passes
/// start at most every [`RECONCILE_EVERY`], so that's at least eight
/// minutes; a restart reads every signature again.
pub const RECONCILE_TRIES: u32 = 5;
/// `getSignaturesForAddress` pages a pass reads at most.
const MAX_PAGES: usize = 10;
const PAGE: usize = 1000;
/// Claims and reports one wallet may ask for a minute (the page polls
/// `/sent` while its claim lands).
pub const PER_WALLET_PER_MIN: u32 = 60;
/// A holder's badge account: Token-2022 with ImmutableOwner and
/// NonTransferableAccount. Its rent (about 0.002 SOL) is the holder's.
pub const BADGE_ACCOUNT_SPACE: usize = 174;

// ---- configuration ----

/// What the badge is called and where it is described. The name, symbol and
/// URI are written into its mint when it is made
/// (`examples/create_badge_mint.rs`), so a live badge's must stay what its
/// mint says.
#[derive(Clone, Debug, PartialEq)]
pub struct BadgeMeta {
    /// `MB_COMMUNITY_BADGE_NAME`
    pub name: String,
    /// `MB_COMMUNITY_BADGE_SYMBOL`
    pub symbol: String,
    /// `MB_COMMUNITY_BADGE_URI`: the metadata's JSON.
    pub uri: String,
    /// `MB_COMMUNITY_BADGE_IMAGE`: the picture the page shows, a path on
    /// this site or an https address the site's image policy allows.
    pub image: String,
}

fn var(k: &str) -> Option<String> {
    std::env::var(k)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

impl BadgeMeta {
    /// From the settings; the error names every one that is missing.
    pub fn from_env() -> Result<BadgeMeta, String> {
        BadgeMeta::read(&var)
    }

    fn read(get: &dyn Fn(&str) -> Option<String>) -> Result<BadgeMeta, String> {
        let mut missing = vec![];
        let mut need = |k: &str| {
            get(k).unwrap_or_else(|| {
                missing.push(k.to_string());
                String::new()
            })
        };
        let m = BadgeMeta {
            name: need("MB_COMMUNITY_BADGE_NAME"),
            symbol: need("MB_COMMUNITY_BADGE_SYMBOL"),
            uri: need("MB_COMMUNITY_BADGE_URI"),
            image: need("MB_COMMUNITY_BADGE_IMAGE"),
        };
        if !missing.is_empty() {
            return Err(format!("not set: {}", missing.join(", ")));
        }
        if !m.uri.starts_with("https://") {
            return Err("MB_COMMUNITY_BADGE_URI: an https address".into());
        }
        let local = m.image.starts_with('/') && !m.image.starts_with("//");
        if !local && !m.image.starts_with("https://") {
            return Err("MB_COMMUNITY_BADGE_IMAGE: a path on this site or an https address".into());
        }
        Ok(m)
    }
}

/// `MB_COMMUNITY_BADGE_SUPPLY`; the examples read it too.
pub fn supply_from_env() -> Result<u64, String> {
    whole("MB_COMMUNITY_BADGE_SUPPLY")
}

fn whole(k: &str) -> Result<u64, String> {
    var(k)
        .ok_or_else(|| format!("{k} is not set"))?
        .replace(['_', ','], "")
        .parse()
        .map_err(|_| format!("{k} is not a whole number"))
}

/// The badge's settings (`MB_COMMUNITY_BADGE_*`). The key never prints.
pub struct BadgeConfig {
    pub mint: String,
    pub meta: BadgeMeta,
    key: Keypair,
    /// Whole tokens.
    pub price: u64,
    /// How many badges there can ever be.
    pub supply: u64,
}

impl std::fmt::Debug for BadgeConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BadgeConfig")
            .field("mint", &self.mint)
            .field("authority", &self.authority())
            .field("price", &self.price)
            .field("supply", &self.supply)
            .finish_non_exhaustive()
    }
}

/// A secret key as base58 (64 bytes) or a JSON array of 64 numbers. The
/// error names neither the value nor any part of it.
pub fn parse_key(s: &str) -> Result<Keypair, String> {
    let s = s.trim();
    let bytes: Vec<u8> = if s.starts_with('[') {
        serde_json::from_str(s).map_err(|_| "not a JSON array of 64 numbers".to_string())?
    } else {
        bs58::decode(s)
            .into_vec()
            .map_err(|_| "neither base58 nor a JSON array".to_string())?
    };
    if bytes.len() != 64 {
        return Err("not a 64-byte keypair".into());
    }
    Keypair::try_from(bytes.as_slice()).map_err(|_| "not a valid keypair".into())
}

impl BadgeConfig {
    pub fn new(
        mint: &str,
        key: Keypair,
        meta: BadgeMeta,
        price: u64,
        supply: u64,
    ) -> Result<BadgeConfig, String> {
        if !is_address(mint) {
            return Err("MB_COMMUNITY_BADGE_MINT is not an address".into());
        }
        if price == 0 {
            return Err("MB_COMMUNITY_BADGE_PRICE must be at least 1".into());
        }
        if supply == 0 {
            return Err("MB_COMMUNITY_BADGE_SUPPLY must be at least 1".into());
        }
        Ok(BadgeConfig {
            mint: mint.to_string(),
            meta,
            key,
            price,
            supply,
        })
    }

    /// From the environment; `None` (off) unless both the mint and the key
    /// are set. With them, every other setting must be there too.
    pub fn from_env() -> Result<Option<BadgeConfig>, String> {
        let (Some(mint), Some(key)) = (
            var("MB_COMMUNITY_BADGE_MINT"),
            var("MB_COMMUNITY_BADGE_KEY"),
        ) else {
            return Ok(None);
        };
        let key = parse_key(&key).map_err(|e| format!("MB_COMMUNITY_BADGE_KEY: {e}"))?;
        BadgeConfig::new(
            &mint,
            key,
            BadgeMeta::from_env()?,
            whole("MB_COMMUNITY_BADGE_PRICE")?,
            supply_from_env()?,
        )
        .map(Some)
    }

    /// The badge key's public key (the mint authority).
    pub fn authority(&self) -> String {
        self.key.pubkey().to_string()
    }
}

/// The badge's state: settings and the reconcile pass's memory.
pub struct Badge {
    pub cfg: BadgeConfig,
    /// When the last reconcile pass started.
    reconciled: Mutex<Option<Instant>>,
    reconcile_lock: tokio::sync::Mutex<()>,
    /// The newest signature a complete pass handled, oldest first, up to
    /// any transaction it couldn't read yet (the next pass reads only newer
    /// ones).
    newest: Mutex<Option<String>>,
    /// Signatures checked and found not to be claims (the mint's creation).
    not_claims: Mutex<HashSet<String>>,
    /// The signature the last pass stopped at (its transaction not
    /// readable yet) and how many passes in a row stopped there.
    waiting: Mutex<Option<(String, u32)>>,
    /// MATRIOSHKA's decimals, once read.
    decimals: Mutex<Option<u8>>,
    /// Requests per wallet in its current minute.
    calls: Mutex<HashMap<String, (Instant, u32)>>,
    /// One claim signed at a time, so the supply check and the hold agree.
    claim_lock: tokio::sync::Mutex<()>,
}

impl Badge {
    pub fn new(cfg: BadgeConfig) -> Badge {
        Badge {
            cfg,
            reconciled: Mutex::new(None),
            reconcile_lock: tokio::sync::Mutex::new(()),
            newest: Mutex::new(None),
            not_claims: Mutex::default(),
            waiting: Mutex::new(None),
            decimals: Mutex::new(None),
            calls: Mutex::default(),
            claim_lock: tokio::sync::Mutex::new(()),
        }
    }

    /// Counts a claim or report from `wallet`; refused past
    /// [`PER_WALLET_PER_MIN`] in a minute.
    fn count(&self, wallet: &str) -> Result<(), ServiceError> {
        let now = Instant::now();
        let minute = Duration::from_secs(60);
        let mut m = self.calls.lock().unwrap_or_else(|e| e.into_inner());
        if m.len() > 10_000 {
            m.retain(|_, (t, _)| now.duration_since(*t) < minute);
        }
        let e = m.entry(wallet.to_string()).or_insert((now, 0));
        if now.duration_since(e.0) >= minute {
            *e = (now, 0);
        }
        e.1 += 1;
        if e.1 > PER_WALLET_PER_MIN {
            return Err(ServiceError::OverBudget(
                "Too many badge requests from this wallet; try again in a minute.".into(),
            ));
        }
        Ok(())
    }

    /// A pass found `sig` listed but its transaction not readable yet:
    /// whether to stop there and read it again next pass (true), or pass
    /// over it, once [`RECONCILE_TRIES`] passes in a row have stopped at it.
    fn wait_for(&self, sig: &str) -> bool {
        let mut w = self.waiting.lock().unwrap_or_else(|e| e.into_inner());
        let tries = match &*w {
            Some((s, n)) if s == sig => n + 1,
            _ => 1,
        };
        if tries < RECONCILE_TRIES {
            *w = Some((sig.to_string(), tries));
            return true;
        }
        *w = None;
        false
    }
}

// ---- instructions (hand-built; LiteSVM checks them against the programs) ----

fn addr(s: &str) -> anyhow::Result<Address> {
    Address::from_str(s).map_err(|_| anyhow!("{s:?} is not an address"))
}

/// System `CreateAccount`: `new` (a signer) gets `lamports` and `space`
/// bytes, owned by `owner`.
pub fn create_account(
    from: &Address,
    new: &Address,
    lamports: u64,
    space: u64,
    owner: &Address,
) -> Instruction {
    let mut data = 0u32.to_le_bytes().to_vec();
    data.extend(lamports.to_le_bytes());
    data.extend(space.to_le_bytes());
    data.extend(owner.to_bytes());
    Instruction {
        program_id: SYSTEM_PROGRAM_ID,
        accounts: vec![AccountMeta::new(*from, true), AccountMeta::new(*new, true)],
        data,
    }
}

/// Token-2022 `InitializeNonTransferableMint` (before `InitializeMint2`).
pub fn initialize_non_transferable_mint(mint: &Address) -> Instruction {
    Instruction {
        program_id: TOKEN_2022_PROGRAM_ID,
        accounts: vec![AccountMeta::new(*mint, false)],
        data: vec![32],
    }
}

/// Token-2022 `MetadataPointerExtension::Initialize` (before
/// `InitializeMint2`): who may move the pointer, and where it points.
pub fn initialize_metadata_pointer(
    mint: &Address,
    authority: Option<&Address>,
    metadata: Option<&Address>,
) -> Instruction {
    let mut data = vec![39, 0];
    data.extend(authority.map_or([0u8; 32], |a| a.to_bytes()));
    data.extend(metadata.map_or([0u8; 32], |a| a.to_bytes()));
    Instruction {
        program_id: TOKEN_2022_PROGRAM_ID,
        accounts: vec![AccountMeta::new(*mint, false)],
        data,
    }
}

/// Token-2022 `InitializeMint2`.
pub fn initialize_mint2(
    mint: &Address,
    decimals: u8,
    mint_authority: &Address,
    freeze_authority: Option<&Address>,
) -> Instruction {
    let mut data = vec![20, decimals];
    data.extend(mint_authority.to_bytes());
    match freeze_authority {
        Some(f) => {
            data.push(1);
            data.extend(f.to_bytes());
        }
        None => data.push(0),
    }
    Instruction {
        program_id: TOKEN_2022_PROGRAM_ID,
        accounts: vec![AccountMeta::new(*mint, false)],
        data,
    }
}

/// The token-metadata interface's `Initialize` discriminator: the first
/// eight bytes of SHA-256("spl_token_metadata_interface:initialize_account").
pub fn metadata_initialize_discriminator() -> [u8; 8] {
    let h = Sha256::digest(b"spl_token_metadata_interface:initialize_account");
    h[..8].try_into().expect("8 bytes")
}

fn borsh_str(out: &mut Vec<u8>, s: &str) {
    out.extend((s.len() as u32).to_le_bytes());
    out.extend(s.as_bytes());
}

/// Token-2022's `TokenMetadata` `Initialize`, stored in the mint itself
/// (after `InitializeMint2`; the mint authority signs).
pub fn initialize_token_metadata(
    mint: &Address,
    update_authority: &Address,
    mint_authority: &Address,
    name: &str,
    symbol: &str,
    uri: &str,
) -> Instruction {
    let mut data = metadata_initialize_discriminator().to_vec();
    borsh_str(&mut data, name);
    borsh_str(&mut data, symbol);
    borsh_str(&mut data, uri);
    Instruction {
        program_id: TOKEN_2022_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(*mint, false),
            AccountMeta::new_readonly(*update_authority, false),
            AccountMeta::new_readonly(*mint, false),
            AccountMeta::new_readonly(*mint_authority, true),
        ],
        data,
    }
}

/// Token-2022 `TransferChecked`.
pub fn transfer_checked(
    source: &Address,
    mint: &Address,
    destination: &Address,
    owner: &Address,
    amount: u64,
    decimals: u8,
) -> Instruction {
    let mut data = vec![12];
    data.extend(amount.to_le_bytes());
    data.push(decimals);
    Instruction {
        program_id: TOKEN_2022_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(*source, false),
            AccountMeta::new_readonly(*mint, false),
            AccountMeta::new(*destination, false),
            AccountMeta::new_readonly(*owner, true),
        ],
        data,
    }
}

/// Token-2022 `MintToChecked`.
pub fn mint_to_checked(
    mint: &Address,
    destination: &Address,
    authority: &Address,
    amount: u64,
    decimals: u8,
) -> Instruction {
    let mut data = vec![14];
    data.extend(amount.to_le_bytes());
    data.push(decimals);
    Instruction {
        program_id: TOKEN_2022_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(*mint, false),
            AccountMeta::new(*destination, false),
            AccountMeta::new_readonly(*authority, true),
        ],
        data,
    }
}

/// The Associated Token program's `Create`: fails when the account exists.
pub fn create_ata(
    payer: &Address,
    owner: &Address,
    mint: &Address,
    token_program: &Address,
) -> Instruction {
    Instruction {
        program_id: ATA_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(*payer, true),
            AccountMeta::new(ata(owner, token_program, mint), false),
            AccountMeta::new_readonly(*owner, false),
            AccountMeta::new_readonly(*mint, false),
            AccountMeta::new_readonly(SYSTEM_PROGRAM_ID, false),
            AccountMeta::new_readonly(*token_program, false),
        ],
        data: vec![0],
    }
}

/// A Token-2022 mint with NonTransferable and MetadataPointer: the base
/// mint padded to an account's 165 bytes, the account-type byte, then the
/// two TLV entries (4 + 0 and 4 + 64 bytes).
pub const BADGE_MINT_SPACE: usize = 165 + 1 + 4 + (4 + 64);

/// The TokenMetadata TLV entry the metadata adds to the mint: its header,
/// the update authority and mint, the three strings, an empty list.
pub fn metadata_tlv_len(name: &str, symbol: &str, uri: &str) -> usize {
    4 + 32 + 32 + (4 + name.len()) + (4 + symbol.len()) + (4 + uri.len()) + 4
}

/// The mint's size once its metadata is written (what its rent covers).
pub fn badge_mint_total_space(m: &BadgeMeta) -> usize {
    BADGE_MINT_SPACE + metadata_tlv_len(&m.name, &m.symbol, &m.uri)
}

/// The badge mint's creation, in order: the account (paid by `payer`,
/// `lamports` = rent for [`badge_mint_total_space`], created at
/// [`BADGE_MINT_SPACE`]: the metadata grows it), NonTransferable, the
/// metadata pointer at itself (moved only by `update_authority`), the mint
/// (decimals 0, no freeze authority), its metadata. Signers: `payer`, the
/// mint's own key, `mint_authority`.
pub fn create_mint_ixs(
    payer: &Address,
    mint: &Address,
    mint_authority: &Address,
    update_authority: &Address,
    lamports: u64,
    meta: &BadgeMeta,
) -> Vec<Instruction> {
    vec![
        create_account(
            payer,
            mint,
            lamports,
            BADGE_MINT_SPACE as u64,
            &TOKEN_2022_PROGRAM_ID,
        ),
        initialize_non_transferable_mint(mint),
        initialize_metadata_pointer(mint, Some(update_authority), Some(mint)),
        initialize_mint2(mint, 0, mint_authority, None),
        initialize_token_metadata(
            mint,
            update_authority,
            mint_authority,
            &meta.name,
            &meta.symbol,
            &meta.uri,
        ),
    ]
}

/// Token-2022 `SetAuthority` (MintTokens → none): no badge can be minted
/// again, by anyone. Run once the supply is reached
/// (`examples/close_badge_minting.rs`).
pub fn remove_mint_authority(mint: &Address, authority: &Address) -> Instruction {
    Instruction {
        program_id: TOKEN_2022_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(*mint, false),
            AccountMeta::new_readonly(*authority, true),
        ],
        // SetAuthority, AuthorityType::MintTokens, COption::None.
        data: vec![6, 0, 0],
    }
}

/// Token-2022 `CloseAccount`: fails unless the account is empty.
pub fn close_account(account: &Address, destination: &Address, owner: &Address) -> Instruction {
    Instruction {
        program_id: TOKEN_2022_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(*account, false),
            AccountMeta::new(*destination, false),
            AccountMeta::new_readonly(*owner, true),
        ],
        data: vec![9],
    }
}

/// What a claim moves and where.
#[derive(Clone, Debug)]
pub struct ClaimParts {
    pub holder: Address,
    pub treasury: Address,
    /// MATRIOSHKA.
    pub token_mint: Address,
    pub token_decimals: u8,
    /// The price in raw units.
    pub price_raw: u64,
    pub badge_mint: Address,
    pub badge_authority: Address,
    /// The holder's badge account exists already: close it (refused
    /// unless empty) before opening it again.
    pub badge_account_exists: bool,
}

/// A claim's instructions, in order.
pub fn claim_ixs(p: &ClaimParts) -> Vec<Instruction> {
    let source = ata(&p.holder, &TOKEN_2022_PROGRAM_ID, &p.token_mint);
    let dest = ata(&p.treasury, &TOKEN_2022_PROGRAM_ID, &p.token_mint);
    let badge_account = ata(&p.holder, &TOKEN_2022_PROGRAM_ID, &p.badge_mint);
    let mut ixs = vec![
        set_compute_unit_limit(CLAIM_CU_LIMIT),
        set_compute_unit_price(CLAIM_CU_PRICE),
        transfer_checked(
            &source,
            &p.token_mint,
            &dest,
            &p.holder,
            p.price_raw,
            p.token_decimals,
        ),
    ];
    if p.badge_account_exists {
        ixs.push(close_account(&badge_account, &p.holder, &p.holder));
    }
    ixs.push(create_ata(
        &p.holder,
        &p.holder,
        &p.badge_mint,
        &TOKEN_2022_PROGRAM_ID,
    ));
    ixs.push(mint_to_checked(
        &p.badge_mint,
        &badge_account,
        &p.badge_authority,
        1,
        0,
    ));
    ixs
}

/// A claim as one v0 transaction paid by the holder, signed by the badge
/// key; the holder's signature is left empty for their wallet.
pub fn claim_tx(
    p: &ClaimParts,
    blockhash: Hash,
    badge_key: &Keypair,
) -> anyhow::Result<VersionedTransaction> {
    if badge_key.pubkey() != p.badge_authority {
        return Err(anyhow!("the badge key isn't the claim's mint authority"));
    }
    let m = v0::Message::try_compile(&p.holder, &claim_ixs(p), &[], blockhash)
        .map_err(|e| anyhow!("compiling the claim: {e}"))?;
    let n = m.header.num_required_signatures as usize;
    let i = m.account_keys[..n]
        .iter()
        .position(|k| *k == p.badge_authority)
        .ok_or_else(|| anyhow!("the badge key isn't a signer of the claim"))?;
    let message = VersionedMessage::V0(m);
    let mut signatures = vec![Signature::default(); n];
    signatures[i] = badge_key.sign_message(&message.serialize());
    Ok(VersionedTransaction {
        signatures,
        message,
    })
}

// ---- reading a landed claim ----

fn short_vec(out: &mut Vec<u8>, mut n: usize) {
    loop {
        let mut b = (n & 0x7f) as u8;
        n >>= 7;
        if n != 0 {
            b |= 0x80;
        }
        out.push(b);
        if n == 0 {
            return;
        }
    }
}

fn key32(v: &Value) -> Option<[u8; 32]> {
    bs58::decode(v.as_str()?).into_vec().ok()?.try_into().ok()
}

fn small(v: &Value) -> Option<u8> {
    v.as_u64().and_then(|n| u8::try_from(n).ok())
}

/// The message bytes a `getTransaction` answer (JSON encoding, legacy or
/// v0) was signed over, rebuilt from its fields. `None` for any other
/// version: a version-1 transaction (SIMD-0385) is laid out differently
/// (its config in place of compute-budget instructions, no lookup tables),
/// and claims are always built as v0, so one is never a claim of ours.
pub fn message_bytes(tx: &Value) -> Option<Vec<u8>> {
    let m = &tx["transaction"]["message"];
    let v0 = match &tx["version"] {
        Value::Number(n) if n.as_u64() == Some(0) => true,
        Value::String(s) if s == "legacy" => false,
        Value::Null => false,
        _ => return None,
    };
    let mut b = vec![];
    if v0 {
        b.push(0x80);
    }
    let h = &m["header"];
    b.push(small(&h["numRequiredSignatures"])?);
    b.push(small(&h["numReadonlySignedAccounts"])?);
    b.push(small(&h["numReadonlyUnsignedAccounts"])?);
    let keys = m["accountKeys"].as_array()?;
    short_vec(&mut b, keys.len());
    for k in keys {
        b.extend(key32(k)?);
    }
    b.extend(key32(&m["recentBlockhash"])?);
    let ixs = m["instructions"].as_array()?;
    short_vec(&mut b, ixs.len());
    for ix in ixs {
        b.push(small(&ix["programIdIndex"])?);
        let accts = ix["accounts"].as_array()?;
        short_vec(&mut b, accts.len());
        for a in accts {
            b.push(small(a)?);
        }
        let data = bs58::decode(ix["data"].as_str()?).into_vec().ok()?;
        short_vec(&mut b, data.len());
        b.extend(data);
    }
    if v0 {
        let lookups = m["addressTableLookups"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        short_vec(&mut b, lookups.len());
        for l in &lookups {
            b.extend(key32(&l["accountKey"])?);
            for k in ["writableIndexes", "readonlyIndexes"] {
                let ix = l[k].as_array()?;
                short_vec(&mut b, ix.len());
                for i in ix {
                    b.push(small(i)?);
                }
            }
        }
    }
    Some(b)
}

/// A landed transaction that is one of our claims.
#[derive(Clone, Debug, PartialEq)]
pub struct LandedClaim {
    /// The fee payer, who received the badge.
    pub wallet: String,
    pub signature: String,
    pub slot: u64,
    pub block_time: Option<i64>,
    /// `meta.err` was null.
    pub succeeded: bool,
}

/// A `getTransaction` answer read as a claim of `badge_mint` co-signed by
/// `authority`, or `None` when it isn't one: it must carry the badge key's
/// valid signature over its message, use no lookup tables, and mint one
/// badge into its fee payer's badge account.
pub fn read_claim(tx: &Value, badge_mint: &str, authority: &str) -> Option<LandedClaim> {
    let m = &tx["transaction"]["message"];
    if m["addressTableLookups"]
        .as_array()
        .is_some_and(|l| !l.is_empty())
    {
        return None;
    }
    let keys: Vec<&str> = m["accountKeys"]
        .as_array()?
        .iter()
        .map(Value::as_str)
        .collect::<Option<_>>()?;
    let sigs: Vec<&str> = tx["transaction"]["signatures"]
        .as_array()?
        .iter()
        .map(Value::as_str)
        .collect::<Option<_>>()?;
    let n = small(&m["header"]["numRequiredSignatures"])? as usize;
    if n == 0 || n > keys.len() || sigs.len() != n {
        return None;
    }
    let i = keys[..n].iter().position(|k| *k == authority)?;
    let msg = message_bytes(tx)?;
    let auth = bs58::decode(authority).into_vec().ok()?;
    if !Signature::from_str(sigs[i]).ok()?.verify(&auth, &msg) {
        return None;
    }
    let wallet = keys[0];
    let badge_account = ata(
        &Address::from_str(wallet).ok()?,
        &TOKEN_2022_PROGRAM_ID,
        &Address::from_str(badge_mint).ok()?,
    )
    .to_string();
    let mut want = vec![14u8];
    want.extend(1u64.to_le_bytes());
    want.push(0);
    let key_at = |v: &Value| small(v).and_then(|i| keys.get(i as usize).copied());
    let mints = m["instructions"].as_array()?.iter().any(|ix| {
        key_at(&ix["programIdIndex"]) == Some(TOKEN_2022)
            && ix["data"]
                .as_str()
                .and_then(|d| bs58::decode(d).into_vec().ok())
                .is_some_and(|d| d == want)
            && ix["accounts"].as_array().is_some_and(|a| {
                a.len() == 3
                    && key_at(&a[0]) == Some(badge_mint)
                    && key_at(&a[1]) == Some(badge_account.as_str())
                    && key_at(&a[2]) == Some(authority)
            })
    });
    if !mints {
        return None;
    }
    Some(LandedClaim {
        wallet: wallet.to_string(),
        signature: sigs[0].to_string(),
        slot: tx["slot"].as_u64()?,
        block_time: tx["blockTime"].as_i64(),
        succeeded: tx["meta"]["err"].is_null(),
    })
}

// ---- token accounts ----

/// A Token-2022 mint's (authority, decimals, supply), from its account.
pub fn read_mint(owner: &str, data: &[u8]) -> Option<(Option<String>, u8, u64)> {
    if owner != TOKEN_2022 || data.len() < 82 || data[45] != 1 {
        return None;
    }
    let authority = (data[0..4] == [1, 0, 0, 0]).then(|| bs58::encode(&data[4..36]).into_string());
    let supply = u64::from_le_bytes(data[36..44].try_into().ok()?);
    Some((authority, data[44], supply))
}

/// A token account's amount (either program's layout).
fn token_amount(data: &[u8]) -> Option<u64> {
    (data.len() >= 165).then(|| u64::from_le_bytes(data[64..72].try_into().expect("8 bytes")))
}

fn account_of(v: &Value) -> Option<(String, Vec<u8>)> {
    use base64::Engine as _;
    let owner = v["owner"].as_str()?.to_string();
    let data = base64::engine::general_purpose::STANDARD
        .decode(v["data"][0].as_str()?)
        .ok()?;
    Some((owner, data))
}

/// Raw units as whole tokens with thousands separators and at most two
/// decimals (cut, never rounded up): `100000000000, 6` → "100,000".
pub fn fmt_tokens(raw: u64, decimals: u8) -> String {
    let scale = 10u128.pow(decimals as u32);
    let whole = raw as u128 / scale;
    let frac = raw as u128 % scale;
    let digits = whole.to_string();
    let mut s = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            s.push(',');
        }
        s.push(c);
    }
    if frac > 0 && decimals > 0 {
        let cents = frac * 100 / scale;
        if cents > 0 {
            let f = format!("{cents:02}");
            s.push('.');
            s.push_str(f.trim_end_matches('0'));
        }
    }
    s
}

fn unix(t: i64) -> Option<DateTime<Utc>> {
    Utc.timestamp_opt(t, 0).single()
}

// ---- the service ----

/// `c` with the Founder Badge from the environment when it is configured
/// (it needs `MB_COMMUNITY_TREASURY` too); a bad setting is logged and
/// leaves the badge off, never the rest of the feature.
pub fn from_env(c: Community) -> Community {
    if !c.has_token() {
        return c;
    }
    match BadgeConfig::from_env() {
        Ok(None) => c,
        Ok(Some(_)) if c.cfg.treasury.is_none() => {
            tracing::error!("the Founder Badge is off: it needs MB_COMMUNITY_TREASURY");
            c
        }
        Ok(Some(cfg)) => {
            tracing::info!(
                mint = %cfg.mint,
                authority = %cfg.authority(),
                price = cfg.price,
                "community: Founder Badge configured"
            );
            c.with_badge(cfg)
        }
        Err(e) => {
            tracing::error!(error = %e, "the Founder Badge is off: bad configuration");
            c
        }
    }
}

impl Community {
    /// The feature with the Founder Badge on.
    pub fn with_badge(mut self, cfg: BadgeConfig) -> Community {
        self.badge = Some(Badge::new(cfg));
        self
    }

    /// The Founder Badge, when it is configured.
    pub fn badge(&self) -> Option<&Badge> {
        self.badge.as_ref()
    }

    fn badge_on(&self) -> Result<(&Badge, &str), ServiceError> {
        let b = self
            .badge
            .as_ref()
            .ok_or_else(|| ServiceError::NotFound("the Founder Badge is off".into()))?;
        let t = self
            .cfg
            .treasury
            .as_deref()
            .ok_or_else(|| ServiceError::NotFound("the Founder Badge is off".into()))?;
        Ok((b, t))
    }

    /// MATRIOSHKA's decimals, read once.
    async fn token_decimals(&self, b: &Badge) -> anyhow::Result<u8> {
        if let Some(d) = *b.decimals.lock().unwrap_or_else(|e| e.into_inner()) {
            return Ok(d);
        }
        let r = self
            .rpc
            .call_with(
                "getAccountInfo",
                json!([self.cfg.mint, {"encoding": "base64", "commitment": "confirmed"}]),
                QUICK,
            )
            .await?;
        let d = account_of(&r.result["value"])
            .and_then(|(o, d)| mint_decimals(&o, &d))
            .ok_or_else(|| anyhow!("the edition's mint can't be read"))?;
        *b.decimals.lock().unwrap_or_else(|e| e.into_inner()) = Some(d);
        Ok(d)
    }
}

/// `GET /api/community/badge`.
pub async fn view(svc: &Service, c: &Arc<Community>) -> Result<Value, ServiceError> {
    let Some(b) = c.badge() else {
        return Ok(json!({"enabled": false}));
    };
    let Some(treasury) = c.cfg.treasury.clone() else {
        return Ok(json!({"enabled": false}));
    };
    maybe_reconcile(svc, c);
    let net = c.cfg.network.name();
    let founders = store::badge_founders(&svc.store.pg, net, &b.cfg.mint).await?;
    let (claimed, held) = store::badge_counts(&svc.store.pg, net, &b.cfg.mint, "", c.now()).await?;
    let decimals = c.token_decimals(b).await.ok();
    let price_raw = decimals.and_then(|d| b.cfg.price.checked_mul(10u64.checked_pow(d as u32)?));
    Ok(json!({
        "enabled": true,
        "name": b.cfg.meta.name,
        "symbol": b.cfg.meta.symbol,
        "mint": b.cfg.mint,
        "price": b.cfg.price,
        "price_raw": price_raw.map(|p| p.to_string()),
        "decimals": decimals,
        "treasury": treasury,
        "image": b.cfg.meta.image,
        "count": founders.len(),
        "supply": b.cfg.supply,
        "claimed": claimed,
        "held": held,
        "left": b.cfg.supply.saturating_sub(claimed + held),
        "founders": founders.iter().map(|f| json!({
            "n": f.n,
            "wallet": f.wallet,
            "at": f.at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            "signature": f.signature,
        })).collect::<Vec<_>>(),
    }))
}

/// `POST /api/community/badge/claim`: the claim transaction for `wallet`
/// (signed in), signed by the badge key.
pub async fn claim(svc: &Service, c: &Community, wallet: &str) -> Result<Value, ServiceError> {
    let (b, treasury) = c.badge_on()?;
    b.count(wallet)?;
    let net = c.cfg.network.name();
    if store::badge_of(&svc.store.pg, net, &b.cfg.mint, wallet)
        .await?
        .is_some()
    {
        return Err(ServiceError::Conflict(
            "This wallet already has its Founder Badge.".into(),
        ));
    }
    let (recorded, _) =
        store::badge_counts(&svc.store.pg, net, &b.cfg.mint, wallet, c.now()).await?;
    if recorded >= b.cfg.supply {
        return Err(sold_out(b.cfg.supply));
    }
    let unread = |e: anyhow::Error| {
        tracing::warn!(error = %e, "community: reading the chain for a badge claim failed");
        ServiceError::Conflict("The chain couldn't be read just now; try again shortly.".into())
    };
    let holder = addr(wallet).map_err(|_| ServiceError::BadRequest("not a wallet".into()))?;
    let (badge_mint, token_mint, treasury_a) = (
        addr(&b.cfg.mint).map_err(unread)?,
        addr(&c.cfg.mint).map_err(unread)?,
        addr(treasury).map_err(unread)?,
    );
    let holder_tokens = ata(&holder, &TOKEN_2022_PROGRAM_ID, &token_mint);
    let holder_badge = ata(&holder, &TOKEN_2022_PROGRAM_ID, &badge_mint);
    let treasury_tokens = ata(&treasury_a, &TOKEN_2022_PROGRAM_ID, &token_mint);
    let keys = [
        badge_mint,
        token_mint,
        holder_tokens,
        holder_badge,
        treasury_tokens,
    ]
    .map(|k| k.to_string());
    let r = c
        .rpc
        .call_with(
            "getMultipleAccounts",
            json!([keys, {"encoding": "base64", "commitment": "confirmed"}]),
            QUICK,
        )
        .await
        .map_err(unread)?;
    let accts: Vec<Option<(String, Vec<u8>)>> = r.result["value"]
        .as_array()
        .ok_or_else(|| unread(anyhow!("getMultipleAccounts: no value")))?
        .iter()
        .map(account_of)
        .collect();
    let get = |i: usize| accts.get(i).cloned().flatten();
    let not_now = |why: &str| {
        tracing::warn!(why, "community: the Founder Badge can't be claimed");
        ServiceError::Conflict("The Founder Badge can't be claimed right now.".into())
    };
    let minted = match get(0).and_then(|(o, d)| read_mint(&o, &d)) {
        None => return Err(not_now("the badge mint isn't on chain")),
        Some((auth, decimals, supply)) => {
            if supply >= b.cfg.supply {
                return Err(sold_out(b.cfg.supply));
            }
            if auth.as_deref() != Some(b.cfg.authority().as_str()) {
                return Err(not_now("the badge key isn't the badge mint's authority"));
            }
            if decimals != 0 {
                return Err(not_now("the badge mint's decimals aren't 0"));
            }
            supply
        }
    };
    let token_decimals = get(1)
        .and_then(|(o, d)| mint_decimals(&o, &d))
        .ok_or_else(|| not_now("the edition's mint can't be read"))?;
    *b.decimals.lock().unwrap_or_else(|e| e.into_inner()) = Some(token_decimals);
    let badge_account = get(3);
    if badge_account
        .as_ref()
        .is_some_and(|(_, d)| token_amount(d).unwrap_or(0) > 0)
    {
        return Err(ServiceError::Conflict(
            "This wallet already has its Founder Badge.".into(),
        ));
    }
    if get(4).is_none() {
        return Err(not_now("the treasury has no token account for the mint"));
    }
    let price_raw = b
        .cfg
        .price
        .checked_mul(10u64.pow(token_decimals as u32))
        .ok_or_else(|| not_now("the price overflows"))?;
    let in_account = get(2).and_then(|(_, d)| token_amount(&d)).unwrap_or(0);
    if in_account < price_raw {
        let total = c.raw_holding(wallet).await.map_err(unread)?;
        if total >= price_raw {
            return Err(ServiceError::BadRequest(crate::community::site::tok(
                "This wallet's MATRIOSHKA isn't in its main token account, so the claim can't take it from there.",
            )));
        }
        return Err(ServiceError::BadRequest(crate::community::site::tformat!(
            "This wallet holds {} MATRIOSHKA outside staking; the badge needs {}.",
            fmt_tokens(total, token_decimals),
            fmt_tokens(price_raw, token_decimals)
        )));
    }
    let bh = c
        .rpc
        .call_with(
            "getLatestBlockhash",
            json!([{"commitment": "confirmed"}]),
            QUICK,
        )
        .await
        .map_err(unread)?;
    let blockhash = bh.result["value"]["blockhash"]
        .as_str()
        .and_then(|s| Hash::from_str(s).ok())
        .ok_or_else(|| unread(anyhow!("getLatestBlockhash: no blockhash")))?;
    let last_valid = bh.result["value"]["lastValidBlockHeight"]
        .as_u64()
        .ok_or_else(|| unread(anyhow!("getLatestBlockhash: no height")))?;
    let parts = ClaimParts {
        holder,
        treasury: treasury_a,
        token_mint,
        token_decimals,
        price_raw,
        badge_mint,
        badge_authority: b.cfg.key.pubkey(),
        badge_account_exists: badge_account.is_some(),
    };
    // The supply: claimed (recorded, or minted if more) plus other wallets'
    // live holds must leave room; then this wallet's hold, then the signature.
    let tx = {
        let _one = b.claim_lock.lock().await;
        let now = c.now();
        let (recorded, held) =
            store::badge_counts(&svc.store.pg, net, &b.cfg.mint, wallet, now).await?;
        let claimed = recorded.max(minted);
        if claimed >= b.cfg.supply {
            return Err(sold_out(b.cfg.supply));
        }
        if claimed + held >= b.cfg.supply {
            return Err(ServiceError::Conflict(format!(
                "The last Founder Badges are being claimed right now. A claim that isn't sent frees its badge within {} minutes; try again then.",
                HOLD.as_secs() / 60
            )));
        }
        let until = now + chrono::Duration::from_std(HOLD).unwrap_or_default();
        store::badge_hold(&svc.store.pg, net, &b.cfg.mint, wallet, until).await?;
        claim_tx(&parts, blockhash, &b.cfg.key).map_err(ServiceError::Internal)?
    };
    let price = fmt_tokens(price_raw, token_decimals);
    let rent = if parts.badge_account_exists {
        "the network fee"
    } else {
        "the network fee and about 0.002 SOL to open the badge's token account"
    };
    Ok(json!({
        "tx": mb_chain::tx_base64(&tx),
        "last_valid_block_height": last_valid,
        "summary": crate::community::site::tformat!(
            "You send {price} MATRIOSHKA to the site's treasury ({}) and get one Founder Badge in this wallet. \
             The badge can't be transferred or sold, and it gives no votes, rewards or rights. \
             Your wallet also pays {rent}.",
            short_wallet(treasury)
        ),
    }))
}

/// All the badges are claimed.
fn sold_out(supply: u64) -> ServiceError {
    ServiceError::Conflict(format!("All {supply} Founder Badges have been claimed."))
}

/// Records a landed claim; its founder number.
async fn record(
    svc: &Service,
    c: &Community,
    b: &Badge,
    claim: &LandedClaim,
) -> anyhow::Result<Option<i64>> {
    let net = c.cfg.network.name();
    store::badge_record(
        &svc.store.pg,
        &store::NewBadge {
            network: net.into(),
            mint: b.cfg.mint.clone(),
            wallet: claim.wallet.clone(),
            signature: claim.signature.clone(),
            slot: claim.slot.min(i64::MAX as u64) as i64,
            block_time: claim.block_time.and_then(unix),
            recorded_at: c.now(),
        },
    )
    .await?;
    c.wallet_cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&claim.wallet);
    Ok(
        store::badge_of(&svc.store.pg, net, &b.cfg.mint, &claim.wallet)
            .await?
            .map(|f| f.n),
    )
}

async fn get_transaction(c: &Community, signature: &str) -> anyhow::Result<Value> {
    Ok(c.rpc
        .call_with(
            "getTransaction",
            json!([signature, {"encoding": "json", "maxSupportedTransactionVersion": MAX_TX_VERSION,
                               "commitment": "confirmed"}]),
            QUICK,
        )
        .await?
        .result)
}

/// `POST /api/community/badge/sent {signature}`: the page reports the
/// claim its wallet sent.
pub async fn sent(
    svc: &Service,
    c: &Community,
    wallet: &str,
    signature: &str,
) -> Result<Value, ServiceError> {
    let (b, _) = c.badge_on()?;
    b.count(wallet)?;
    let signature = signature.trim();
    if Signature::from_str(signature).is_err() {
        return Err(ServiceError::BadRequest(
            "signature must be a transaction signature".into(),
        ));
    }
    let not_ours = || {
        ServiceError::BadRequest(
            "That transaction isn't a Founder Badge claim for this wallet.".into(),
        )
    };
    let net = c.cfg.network.name();
    if store::badge_signature_known(&svc.store.pg, signature).await? {
        let mine = store::badge_of(&svc.store.pg, net, &b.cfg.mint, wallet).await?;
        return match mine {
            Some(f) if f.signature == signature => Ok(json!({"state": "recorded", "n": f.n})),
            _ => Err(not_ours()),
        };
    }
    let tx = get_transaction(c, signature).await.map_err(|e| {
        tracing::warn!(error = %e, "community: reading a badge claim failed");
        ServiceError::Conflict("The chain couldn't be read just now; try again shortly.".into())
    })?;
    if tx.is_null() {
        return Ok(json!({"state": "pending"}));
    }
    let claim = read_claim(&tx, &b.cfg.mint, &b.cfg.authority())
        .filter(|cl| cl.wallet == wallet && cl.signature == signature)
        .ok_or_else(not_ours)?;
    if !claim.succeeded {
        return Ok(json!({"state": "failed"}));
    }
    let n = record(svc, c, b, &claim).await?;
    Ok(json!({"state": "recorded", "n": n}))
}

/// Starts a reconcile pass in the background when the last one is older
/// than [`RECONCILE_EVERY`].
pub fn maybe_reconcile(svc: &Service, c: &Arc<Community>) {
    let Some(b) = c.badge() else { return };
    {
        let mut at = b.reconciled.lock().unwrap_or_else(|e| e.into_inner());
        if at.is_some_and(|t| t.elapsed() < RECONCILE_EVERY) {
            return;
        }
        *at = Some(Instant::now());
    }
    let (store, c) = (svc.store.clone(), c.clone());
    tokio::spawn(async move {
        match reconcile(&store, &c).await {
            Ok(n) if n > 0 => tracing::info!(claims = n, "community: badge claims reconciled"),
            Ok(_) => {}
            Err(e) => tracing::warn!(error = %e, "community: reconciling badge claims failed"),
        }
    });
}

/// Records every landed claim among the badge mint's transactions that
/// isn't recorded yet (claims whose page never reported them). Reads only
/// signatures newer than the newest a complete pass handled. A listed
/// transaction the RPC can't return yet stops the pass there, so the next
/// pass reads it again (up to [`RECONCILE_TRIES`] passes, then it is passed
/// over, logged). One pass at a time; a pass already running makes this
/// return 0.
pub async fn reconcile(st: &Store, c: &Community) -> anyhow::Result<usize> {
    let Some(b) = c.badge() else { return Ok(0) };
    let Ok(_guard) = b.reconcile_lock.try_lock() else {
        return Ok(0);
    };
    *b.reconciled.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    let until = b.newest.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let mut sigs: Vec<(String, bool)> = vec![];
    let mut before: Option<String> = None;
    // Read down to the last pass's newest, or to the mint's first; a pass
    // cut short by MAX_PAGES leaves the marker where it was.
    let mut complete = false;
    for _ in 0..MAX_PAGES {
        let mut opts = json!({"limit": PAGE, "commitment": "confirmed"});
        if let Some(u) = &until {
            opts["until"] = json!(u);
        }
        if let Some(bf) = &before {
            opts["before"] = json!(bf);
        }
        let r = c
            .rpc
            .call_with("getSignaturesForAddress", json!([b.cfg.mint, opts]), QUICK)
            .await?;
        let page = r
            .result
            .as_array()
            .ok_or_else(|| anyhow!("getSignaturesForAddress: not a list"))?;
        let mut reached = false;
        for s in page {
            let Some(sig) = s["signature"].as_str() else {
                continue;
            };
            if until.as_deref() == Some(sig) {
                reached = true;
                break;
            }
            sigs.push((sig.to_string(), s["err"].is_null()));
        }
        if reached || page.len() < PAGE {
            complete = true;
            break;
        }
        before = page
            .last()
            .and_then(|s| s["signature"].as_str())
            .map(String::from);
    }
    let svc_net = c.cfg.network.name();
    let authority = b.cfg.authority();
    let mut recorded = 0;
    // The newest signature handled so far: where the next pass starts.
    let mut done = until.clone();
    // Oldest first, so founders appear in order in the logs and the marker
    // never moves past a transaction that couldn't be read yet.
    for (sig, ok) in sigs.iter().rev() {
        if !ok
            || b.not_claims
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .contains(sig)
            || store::badge_signature_known(&st.pg, sig).await?
        {
            done = Some(sig.clone());
            continue;
        }
        let tx = get_transaction(c, sig).await?;
        if tx.is_null() {
            if b.wait_for(sig) {
                tracing::info!(
                    signature = %sig,
                    "community: a badge transaction isn't readable yet; the next pass reads it again"
                );
                break;
            }
            tracing::error!(
                signature = %sig,
                passes = RECONCILE_TRIES,
                "community: a badge transaction is still unreadable; passing over it (a restart reads it again)"
            );
            done = Some(sig.clone());
            continue;
        }
        match read_claim(&tx, &b.cfg.mint, &authority) {
            Some(cl) if cl.succeeded => {
                let inserted = store::badge_record(
                    &st.pg,
                    &store::NewBadge {
                        network: svc_net.into(),
                        mint: b.cfg.mint.clone(),
                        wallet: cl.wallet.clone(),
                        signature: cl.signature.clone(),
                        slot: cl.slot.min(i64::MAX as u64) as i64,
                        block_time: cl.block_time.and_then(unix),
                        recorded_at: c.now(),
                    },
                )
                .await?;
                if inserted {
                    recorded += 1;
                }
            }
            _ => {
                b.not_claims
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(sig.clone());
            }
        }
        done = Some(sig.clone());
    }
    if complete && done.is_some() {
        *b.newest.lock().unwrap_or_else(|e| e.into_inner()) = done;
    }
    Ok(recorded)
}

/// At start: says whether the badge key is the badge mint's authority (a
/// warning when not, or when the mint can't be read), then reconciles.
pub fn start(svc: &Service, c: &Arc<Community>) {
    let Some(b) = c.badge() else { return };
    let (authority, mint) = (b.cfg.authority(), b.cfg.mint.clone());
    let (store, c) = (svc.store.clone(), c.clone());
    tokio::spawn(async move {
        let r = c
            .rpc
            .call_with(
                "getAccountInfo",
                json!([mint, {"encoding": "base64", "commitment": "confirmed"}]),
                QUICK,
            )
            .await;
        match r.map(|r| account_of(&r.result["value"]).and_then(|(o, d)| read_mint(&o, &d))) {
            Ok(Some((Some(a), 0, _))) if a == authority => {
                tracing::info!(%mint, %authority, "community: the Founder Badge is on")
            }
            Ok(Some(_)) => tracing::warn!(
                %mint,
                %authority,
                "community: the badge key isn't the badge mint's authority (or its decimals aren't 0); claims will be refused"
            ),
            Ok(None) => tracing::warn!(%mint, "community: the badge mint isn't on chain yet"),
            Err(e) => tracing::warn!(error = %e, "community: reading the badge mint failed"),
        }
        if let Err(e) = reconcile(&store, &c).await {
            tracing::warn!(error = %e, "community: reconciling badge claims failed");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_parse_from_base58_or_json_without_echoing_them() {
        let k = Keypair::new_from_array([7u8; 32]);
        let b58 = bs58::encode(k.to_bytes()).into_string();
        assert_eq!(parse_key(&b58).unwrap().pubkey(), k.pubkey());
        let arr = serde_json::to_string(&k.to_bytes().to_vec()).unwrap();
        assert_eq!(parse_key(&arr).unwrap().pubkey(), k.pubkey());
        for bad in [
            "nope!".to_string(),
            "[1,2,3]".into(),
            b58[..40].to_string(),
            "[".into(),
        ] {
            let e = parse_key(&bad).unwrap_err();
            assert!(!e.contains(&bad) || bad.len() < 3, "{e}");
            assert!(!e.contains(&b58[..10]), "{e}");
        }
        // A keypair whose public half doesn't match its secret is refused.
        let mut bytes = k.to_bytes();
        bytes[40] ^= 1;
        assert!(parse_key(&bs58::encode(bytes).into_string()).is_err());
        let make = |mint: &str, price, supply| {
            BadgeConfig::new(mint, k.insecure_clone(), meta(), price, supply)
        };
        let mint = k.pubkey().to_string();
        let cfg = make(&mint, 5, 1).unwrap();
        let dbg = format!("{cfg:?}");
        assert!(!dbg.contains(&b58), "{dbg}");
        assert!(make("x", 5, 1).is_err());
        assert!(make(&mint, 0, 1).is_err());
        assert!(make(&mint, 5, 0).is_err());
    }

    fn meta() -> BadgeMeta {
        BadgeMeta {
            name: "Early Badge".into(),
            symbol: "EARLY".into(),
            uri: "https://brain.example/badges/early.json".into(),
            image: "/badges/early.png".into(),
        }
    }

    #[test]
    fn the_badges_words_come_from_the_settings_with_no_default() {
        let all = [
            ("MB_COMMUNITY_BADGE_NAME", "Early Badge"),
            ("MB_COMMUNITY_BADGE_SYMBOL", "EARLY"),
            (
                "MB_COMMUNITY_BADGE_URI",
                "https://brain.example/badges/early.json",
            ),
            ("MB_COMMUNITY_BADGE_IMAGE", "/badges/early.png"),
        ];
        let read = |set: &[(&str, &str)]| {
            BadgeMeta::read(&|k| {
                set.iter()
                    .find(|(n, _)| *n == k)
                    .map(|(_, v)| v.to_string())
            })
        };
        assert_eq!(read(&all).unwrap(), meta());
        let e = read(&all[..2]).unwrap_err();
        assert!(
            e.contains("BADGE_URI") && e.contains("BADGE_IMAGE") && !e.contains("BADGE_NAME"),
            "{e}"
        );
        for (i, bad) in [(2, "http://brain.example/x.json"), (3, "//evil.example/x")] {
            let mut set = all;
            set[i].1 = bad;
            assert!(read(&set).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_metadata_discriminator_and_sizes() {
        assert_eq!(
            metadata_initialize_discriminator(),
            [210, 225, 30, 162, 88, 184, 77, 141]
        );
        assert_eq!(BADGE_MINT_SPACE, 238);
        assert_eq!(
            metadata_tlv_len("ab", "c", "d"),
            4 + 64 + 4 + 2 + 4 + 1 + 4 + 1 + 4
        );
        assert_eq!(
            badge_mint_total_space(&meta()),
            238 + metadata_tlv_len(&meta().name, &meta().symbol, &meta().uri)
        );
    }

    #[test]
    fn tokens_format_with_separators() {
        assert_eq!(fmt_tokens(100_000_000_000, 6), "100,000");
        assert_eq!(fmt_tokens(50_000_000_000, 6), "50,000");
        assert_eq!(fmt_tokens(999_999_990_000, 6), "999,999.99");
        assert_eq!(fmt_tokens(1_234_500_000, 6), "1,234.5");
        assert_eq!(fmt_tokens(1_000_001, 6), "1");
        assert_eq!(fmt_tokens(0, 6), "0");
        assert_eq!(fmt_tokens(1_000, 0), "1,000");
    }

    fn parts(holder: &Keypair, badge: &Keypair) -> ClaimParts {
        ClaimParts {
            holder: holder.pubkey(),
            treasury: Address::new_from_array([3; 32]),
            token_mint: Address::new_from_array([4; 32]),
            token_decimals: 6,
            price_raw: 100_000_000_000,
            badge_mint: Address::new_from_array([5; 32]),
            badge_authority: badge.pubkey(),
            badge_account_exists: false,
        }
    }

    /// A claim reads back as one from `getTransaction`'s JSON (the fake's
    /// rendering of the wire bytes), and only with the badge key's valid
    /// signature, its fee payer as the wallet and the mint of our badge.
    #[test]
    fn a_claim_reads_back_only_when_the_badge_key_signed_it() {
        let (holder, badge) = (Keypair::new(), Keypair::new());
        let p = parts(&holder, &badge);
        let mint = p.badge_mint.to_string();
        let auth = badge.pubkey().to_string();
        let mut tx = claim_tx(&p, Hash::new_from_array([9; 32]), &badge).unwrap();
        assert_eq!(tx.signatures.len(), 2);
        assert_eq!(
            tx.signatures[0],
            Signature::default(),
            "the holder's is empty"
        );
        tx.signatures[0] = holder.sign_message(&tx.message.serialize());
        let json = |tx: &VersionedTransaction| {
            mb_fakes::solana::transaction_json(&mb_chain::tx_base64(tx), 1234, 1_800_000_000)
                .unwrap()
        };
        let j = json(&tx);
        assert_eq!(message_bytes(&j).unwrap(), tx.message.serialize());
        let cl = read_claim(&j, &mint, &auth).unwrap();
        assert_eq!(cl.wallet, holder.pubkey().to_string());
        assert_eq!(cl.signature, tx.signatures[0].to_string());
        assert_eq!(
            (cl.slot, cl.block_time, cl.succeeded),
            (1234, Some(1_800_000_000), true)
        );
        // Another badge or another authority: not a claim of ours.
        assert!(read_claim(&j, &Address::new_from_array([6; 32]).to_string(), &auth).is_none());
        assert!(read_claim(&j, &mint, &holder.pubkey().to_string()).is_none());
        // The badge key's signature replaced: refused.
        let mut forged = tx.clone();
        forged.signatures[1] = holder.sign_message(&forged.message.serialize());
        assert!(read_claim(&json(&forged), &mint, &auth).is_none());
        // A failed claim reads back as failed.
        let mut failed = j.clone();
        failed["meta"]["err"] = json!({"InstructionError": [2, {"Custom": 1}]});
        assert!(!read_claim(&failed, &mint, &auth).unwrap().succeeded);
        // A badge account already there: closed first, then opened again.
        let mut p2 = p.clone();
        p2.badge_account_exists = true;
        let data = |p: &ClaimParts| {
            claim_ixs(p)[3..]
                .iter()
                .map(|i| i.data.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(data(&p2)[..2], [vec![9], vec![0]]);
        assert_eq!(data(&p)[0], vec![0]);
        // A wrong key can't sign a claim.
        assert!(claim_tx(&p, Hash::default(), &holder).is_err());
    }

    /// Version-1 answers (SIMD-0385) are read without error and are never
    /// claims: the recorded mainnet one, and a real claim's answer
    /// relabelled as version 1 (its v0 signatures can't be over a v1
    /// message).
    #[test]
    fn a_version_1_transaction_is_never_a_claim() {
        let (holder, badge) = (Keypair::new(), Keypair::new());
        let p = parts(&holder, &badge);
        let (mint, auth) = (p.badge_mint.to_string(), badge.pubkey().to_string());
        let mut tx = claim_tx(&p, Hash::new_from_array([9; 32]), &badge).unwrap();
        tx.signatures[0] = holder.sign_message(&tx.message.serialize());
        let j = mb_fakes::solana::transaction_json(&mb_chain::tx_base64(&tx), 7, 1_800_000_000)
            .unwrap();
        assert!(read_claim(&j, &mint, &auth).is_some());
        let v1 = mb_fakes::fixtures::as_version_1(&j);
        assert_eq!(message_bytes(&v1), None);
        assert_eq!(read_claim(&v1, &mint, &auth), None);
        let real = mb_fakes::fixtures::v1_transaction();
        assert_eq!(message_bytes(&real), None);
        assert_eq!(read_claim(&real, &mint, &auth), None);
    }
}
