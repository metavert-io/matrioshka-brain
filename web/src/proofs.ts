// Proof of foresight in the browser: the same checks as the Rust crate
// (crates/anchor/src/lib.rs, `Proof::check` and `check_chain`) and
// scripts/verify_anchor.py, with the same error codes, using the browser's
// own SHA-256 (crypto.subtle). Every record's proof can be checked here
// against Solana's public RPC without trusting the brain.
//
// Pure functions plus `fetchTx`; tested by proofs.test.ts (node --test)
// against crates/anchor/vectors.json.

export const DOMAIN = 'mb-anchor/1'
export const PROOF_FORMAT = 'mb-proof/1'
export const MEMO_PROGRAM = 'MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr'
/** The newest transaction version getTransaction asks for. Mainnet carries
 * version-1 transactions (SIMD-0385); a node refuses one to a request
 * asking for less, so an anchor sent as version 1 could never be verified.
 * Their JSON reads like v0's (a transactionConfig in the message, no lookup
 * tables). Same as mb_types::MAX_TX_VERSION and verify_anchor.py's. */
export const MAX_TX_VERSION = 1
export const KINDS = ['journal', 'policy', 'model', 'memo', 'proposal', 'community'] as const
export type Kind = (typeof KINDS)[number]

/** The public RPC of each network: what "Verify on Solana" asks by
 * default (localnet: a local validator's default address, as in `mb
 * verify` and scripts/verify_anchor.py). */
export const PUBLIC_RPC: Record<string, string> = {
  mainnet: 'https://api.mainnet-beta.solana.com',
  devnet: 'https://api.devnet.solana.com',
  localnet: 'http://127.0.0.1:8899',
}

export type Step = { side: 'left' | 'right'; hash: string }
export type Landing = { signature: string; slot: number; block_time?: number | null }

/** `mb-proof/1`, as the brain serves it. */
export type Proof = {
  format: string
  kind: Kind
  ref: string
  /** The committed bytes, base64. */
  content: string
  leaf: string
  index: number
  count: number
  path: Step[]
  root: string
  batch: number
  memo: string
  network: string
  /** Required: a proof without it is not one (`format`). */
  anchor_key: string
  landing?: Landing | null
}

/** What a verifier reads from the chain about the batch's transaction. */
export type ChainTx = { memos: string[]; succeeded: boolean; signers: string[]; slot?: number | null; block_time?: number | null }

export type Code = 'format' | 'content' | 'leaf' | 'path' | 'memo' | 'not_landed' | 'tx_failed' | 'signer' | 'chain_memo' | 'landing'

/** mb_anchor::VerifyError's messages, word for word. */
export const MESSAGES: Record<Code, string> = {
  format: 'not an mb-proof/1 proof',
  content: 'the content is not valid base64',
  leaf: 'the content does not hash to the leaf (the record differs from what was committed)',
  path: 'the path does not lead from the leaf to the root',
  memo: 'the memo does not name this root, batch and count',
  not_landed: 'the batch has not landed on Solana yet',
  tx_failed: 'the transaction failed on chain',
  signer: 'the transaction is not signed by the anchor key',
  chain_memo: 'the transaction carries no memo matching this proof',
  landing: "the proof's landing slot or time differs from the chain's",
}

export type Outcome = { ok: true } | { ok: false; code: Code; message: string }
const fail = (code: Code): Outcome => ({ ok: false, code, message: MESSAGES[code] })

// ---- bytes ---------------------------------------------------------------

type Bytes = Uint8Array<ArrayBuffer>
const bytesOf = (n: number): Bytes => new Uint8Array(new ArrayBuffer(n))
const utf8 = (s: string): Bytes => {
  const e = new TextEncoder().encode(s)
  const b = bytesOf(e.length)
  b.set(e)
  return b
}

function concat(parts: Uint8Array[]): Bytes {
  const out = bytesOf(parts.reduce((n, p) => n + p.length, 0))
  let at = 0
  for (const p of parts) {
    out.set(p, at)
    at += p.length
  }
  return out
}

async function sha256(parts: Uint8Array[]): Promise<Bytes> {
  const d = await crypto.subtle.digest('SHA-256', concat(parts))
  return new Uint8Array(d)
}

export const hex = (b: Uint8Array) => Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('')

const sameBytes = (a: Uint8Array | null, b: Uint8Array | null) => a != null && b != null && a.length === b.length && a.every((x, i) => x === b[i])

const HEX_PAIR = /^(\+[0-9A-Fa-f]|[0-9A-Fa-f]{2})$/

/** 64 hex → 32 bytes, else null. Accepts exactly what the Rust `unhex`
 * accepts: either case, and (like u8::from_str_radix) a pair may be "+"
 * and one digit. */
export function unhex(s: unknown): Bytes | null {
  if (typeof s !== 'string' || s.length !== 64 || !/^[ -~]*$/.test(s)) return null
  const out = bytesOf(32)
  for (let i = 0; i < 32; i++) {
    const pair = s.slice(2 * i, 2 * i + 2)
    if (!HEX_PAIR.test(pair)) return null
    out[i] = parseInt(pair.replace('+', ''), 16)
  }
  return out
}

const B64_SHAPE = /^[A-Za-z0-9+/]*={0,2}$/

/** Standard base64 with canonical padding and zero trailing bits, as the
 * Rust crate's decoder reads it (atob alone is lenient). */
export function base64Strict(s: string): Bytes | null {
  if (s.length % 4 !== 0 || !B64_SHAPE.test(s)) return null
  let bin: string
  try {
    bin = atob(s)
  } catch {
    return null
  }
  const out = bytesOf(bin.length)
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i)
  return btoa(bin) === s ? out : null
}

export function base64Encode(b: Uint8Array): string {
  let bin = ''
  for (const x of b) bin += String.fromCharCode(x)
  return btoa(bin)
}

const B58 = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'

export function base58Decode(s: string): Bytes {
  let n = 0n
  for (const c of s) {
    const i = B58.indexOf(c)
    if (i < 0) throw new Error('not base58')
    n = n * 58n + BigInt(i)
  }
  const body: number[] = []
  while (n > 0n) {
    body.unshift(Number(n & 0xffn))
    n >>= 8n
  }
  let zeros = 0
  while (zeros < s.length && s[zeros] === '1') zeros++
  const out = bytesOf(zeros + body.length)
  out.set(body, zeros)
  return out
}

export function base58Encode(b: Uint8Array): string {
  let n = 0n
  for (const x of b) n = (n << 8n) | BigInt(x)
  let out = ''
  while (n > 0n) {
    out = B58[Number(n % 58n)] + out
    n /= 58n
  }
  let zeros = 0
  while (zeros < b.length && b[zeros] === 0) zeros++
  return '1'.repeat(zeros) + out
}

/** Rust's str::trim: Unicode White_Space at both ends. (JavaScript's trim
 * also strips U+FEFF and keeps U+0085, so it can't be used.) */
const RUST_WS = '\t\n\v\f\r \u0085                 　'
export function rustTrim(s: string): string {
  let a = 0
  let b = s.length
  while (a < b && RUST_WS.includes(s[a])) a++
  while (b > a && RUST_WS.includes(s[b - 1])) b--
  return s.slice(a, b)
}

// ---- the format ----------------------------------------------------------

/** leaf = SHA-256(0x00 ‖ "mb-anchor/1" ‖ 0x00 ‖ kind ‖ 0x00 ‖ ref ‖ 0x00 ‖ content) */
export function leafHash(kind: string, ref: string, content: Uint8Array): Promise<Bytes> {
  const z = new Uint8Array([0])
  return sha256([z, utf8(DOMAIN), z, utf8(kind), z, utf8(ref), z, content])
}

export function nodeHash(left: Uint8Array, right: Uint8Array): Promise<Bytes> {
  return sha256([new Uint8Array([1]), left, right])
}

async function up(level: Uint8Array[]): Promise<Uint8Array[]> {
  const out: Uint8Array[] = []
  for (let i = 0; i < level.length; i += 2) out.push(i + 1 < level.length ? await nodeHash(level[i], level[i + 1]) : level[i])
  return out
}

/** The root over `leaves` in order (an odd node moves up unchanged); null for none. */
export async function rootOf(leaves: Uint8Array[]): Promise<Uint8Array | null> {
  if (!leaves.length) return null
  let level = leaves
  while (level.length > 1) level = await up(level)
  return level[0]
}

/** The path from leaf `index` to the root. */
export async function pathOf(leaves: Uint8Array[], index: number): Promise<Step[]> {
  const steps: Step[] = []
  let level = leaves
  let i = index
  while (level.length > 1) {
    const sib = i ^ 1
    if (sib < level.length) steps.push({ side: sib < i ? 'left' : 'right', hash: hex(level[sib]) })
    level = await up(level)
    i = Math.floor(i / 2)
  }
  return steps
}

/** The root a path leads to from `leaf`; null if a step's hash isn't 64 hex. */
export async function fold(leaf: Uint8Array, path: Step[]): Promise<Uint8Array | null> {
  let cur = leaf
  for (const s of path) {
    const sib = unhex(s.hash)
    if (!sib) return null
    cur = s.side === 'left' ? await nodeHash(sib, cur) : await nodeHash(cur, sib)
  }
  return cur
}

export const memoText = (root: Uint8Array, batch: number | bigint, count: number | bigint) => `${DOMAIN} ${hex(root)} ${batch} ${count}`

const I64 = [-(2n ** 63n), 2n ** 63n - 1n] as const
const U64 = [0n, 2n ** 64n - 1n] as const

function rustInt(s: string, signed: boolean, [lo, hi]: readonly [bigint, bigint]): bigint | null {
  if (!(signed ? /^[+-]?[0-9]+$/ : /^\+?[0-9]+$/).test(s)) return null
  const v = BigInt(s.replace('+', ''))
  return v >= lo && v <= hi ? v : null
}

/** An anchor memo parsed back; null if it isn't one. */
export function parseMemo(s: string): { root: Uint8Array; batch: bigint; count: bigint } | null {
  const it = rustTrim(s).split(' ')
  if (it.length !== 4 || it[0] !== DOMAIN) return null
  const root = unhex(it[1])
  const batch = rustInt(it[2], true, I64)
  const count = rustInt(it[3], false, U64)
  return root && batch != null && count != null ? { root, batch, count } : null
}

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v)
const isUint = (v: unknown) => typeof v === 'number' && Number.isSafeInteger(v) && v >= 0
const isInt = (v: unknown) => typeof v === 'number' && Number.isSafeInteger(v)

/** The JSON as a Proof, if it has the shape serde needs (extra fields are
 * ignored, as serde ignores them); else null, which checks as `format`.
 * Unlike Rust, integers past 2^53 are refused: JSON numbers that large
 * don't survive JavaScript. */
export function asProof(v: unknown): Proof | null {
  if (!isObj(v)) return null
  for (const k of ['format', 'ref', 'content', 'leaf', 'root', 'memo', 'network']) if (typeof v[k] !== 'string') return null
  if (!KINDS.includes(v.kind as Kind)) return null
  if (!isUint(v.index) || !isUint(v.count) || !isInt(v.batch)) return null
  if (!Array.isArray(v.path) || !v.path.every((s) => isObj(s) && (s.side === 'left' || s.side === 'right') && typeof s.hash === 'string')) return null
  if (typeof v.anchor_key !== 'string') return null
  const l = v.landing
  if (l != null) {
    if (!isObj(l) || typeof l.signature !== 'string' || !isUint(l.slot)) return null
    if (l.block_time != null && !isInt(l.block_time)) return null
  }
  return v as unknown as Proof
}

/** Proof::check: everything that doesn't need the chain. */
export async function check(v: unknown): Promise<Outcome> {
  const p = asProof(v)
  if (!p || p.format !== PROOF_FORMAT) return fail('format')
  const content = base64Strict(p.content)
  if (!content) return fail('content')
  const l = await leafHash(p.kind, p.ref, content)
  if (!sameBytes(unhex(p.leaf), l)) return fail('leaf')
  const r = unhex(p.root)
  if (!r || !sameBytes(await fold(l, p.path), r)) return fail('path')
  const m = parseMemo(p.memo)
  if (!m || !sameBytes(m.root, r) || m.batch !== BigInt(p.batch) || m.count !== BigInt(p.count)) return fail('memo')
  return { ok: true }
}

/** Proof::check_chain: `check`, then the transaction as fetched from
 * Solana, including that it landed at the proof's slot (and block time,
 * when both are known). */
export async function checkChain(v: unknown, tx: ChainTx): Promise<Outcome> {
  const c = await check(v)
  if (!c.ok) return c
  const p = v as Proof
  const l = p.landing
  if (l == null) return fail('not_landed')
  if (!tx.succeeded) return fail('tx_failed')
  if (!tx.signers.includes(p.anchor_key)) return fail('signer')
  const want = rustTrim(p.memo)
  if (!tx.memos.some((m) => rustTrim(m) === want)) return fail('chain_memo')
  if (!isUint(tx.slot) || tx.slot !== l.slot) return fail('landing')
  if (l.block_time != null && tx.block_time != null && l.block_time !== tx.block_time) return fail('landing')
  return { ok: true }
}

/** Proof::check_key: the proof's anchor key is `pinned` (else `signer`). */
export function checkKey(p: Proof, pinned: string): Outcome {
  return p.anchor_key === rustTrim(pinned) ? { ok: true } : fail('signer')
}

// ---- the transaction -----------------------------------------------------

type RawIx = { programIdIndex?: unknown; data?: unknown }
type RawTx = {
  slot?: number
  blockTime?: number | null
  meta?: { err?: unknown; loadedAddresses?: { writable?: string[]; readonly?: string[] } } | null
  transaction?: { message?: { accountKeys?: unknown; header?: { numRequiredSignatures?: unknown }; instructions?: RawIx[] } }
}

/** A getTransaction result (encoding "json") as a ChainTx; null if not
 * found. Memos are the data (base58 → UTF-8) of the top-level instructions
 * whose program is the Memo program; signers are the first
 * numRequiredSignatures account keys; it succeeded when meta.err is null.
 * Throws if the reply isn't a transaction. */
export function parseTransaction(result: unknown): ChainTx | null {
  if (result == null) return null
  const r = result as RawTx
  const msg = r.transaction?.message
  const n = msg?.header?.numRequiredSignatures
  if (!msg || !Array.isArray(msg.accountKeys) || typeof n !== 'number') throw new Error("the RPC's answer isn't a transaction this page can read")
  const statics = msg.accountKeys as string[]
  const loaded = r.meta?.loadedAddresses ?? {}
  const keys = [...statics, ...(loaded.writable ?? []), ...(loaded.readonly ?? [])]
  const memos: string[] = []
  for (const ix of msg.instructions ?? []) {
    const i = ix.programIdIndex
    if (typeof i !== 'number' || keys[i] !== MEMO_PROGRAM) continue
    try {
      memos.push(new TextDecoder('utf-8', { fatal: true }).decode(base58Decode(typeof ix.data === 'string' ? ix.data : '')))
    } catch {
      // Not text, so it can't be an anchor memo.
    }
  }
  return { memos, succeeded: r.meta != null && r.meta.err == null, signers: statics.slice(0, n), slot: r.slot ?? null, block_time: r.blockTime ?? null }
}

/** Where a URL points, without its path or query (an RPC URL can carry a key). */
export function hostOf(url: string): string {
  try {
    return new URL(url).host
  } catch {
    return 'the RPC'
  }
}

/** getTransaction over JSON-RPC: the ChainTx, or null if the RPC doesn't
 * know the transaction. Throws with plain words when the RPC can't answer. */
export async function fetchTx(rpcUrl: string, signature: string, f: typeof fetch = fetch): Promise<ChainTx | null> {
  const where = hostOf(rpcUrl)
  let r: Response
  try {
    r = await f(rpcUrl, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({
        jsonrpc: '2.0',
        id: 1,
        method: 'getTransaction',
        params: [signature, { encoding: 'json', maxSupportedTransactionVersion: MAX_TX_VERSION, commitment: 'confirmed' }],
      }),
    })
  } catch {
    throw new Error(`${where} didn't answer (it may be down, or blocking requests from browsers)`)
  }
  if (r.status === 429) throw new Error(`${where} is limiting requests; try again in a minute`)
  if (!r.ok) throw new Error(`${where} answered HTTP ${r.status}`)
  const v = (await r.json().catch(() => null)) as { result?: unknown; error?: { message?: string } } | null
  if (!v || typeof v !== 'object') throw new Error(`${where} didn't answer with JSON`)
  if (v.error) throw new Error(`${where} refused: ${v.error.message ?? 'an error'}`)
  return parseTransaction(v.result)
}

// ---- the brain's API -----------------------------------------------------

/** `GET /api/proofs/{record}` (mb-proof-view/1). */
export type ProofView = {
  format: 'mb-proof-view/1'
  record: string
  state: 'landed' | 'pending' | 'failed' | 'not_batched' | 'not_found'
  proof: Proof | null
  /** The record's bytes now, compared with what was committed (null: unknown). */
  current_matches: boolean | null
  explorer: string | null
  detail: string
}

export type AnchorBatch = {
  id: number
  root: string
  count: number
  /** First and last ref of each kind in the batch. */
  ranges: Partial<Record<Kind, [string | number, string | number]>>
  state: 'pending' | 'landed' | 'failed'
  signature: string | null
  slot: number | null
  block_time: string | number | null
  created_at: string
  explorer: string | null
}

export type AnchorState = {
  state: 'off' | 'waiting' | 'running' | 'paused' | 'failing'
  detail: string
  last_batch?: number | null
  last_landed_at?: string | number | null
  pending_leaves?: number
  balance_lamports?: number | null
  anchor_key?: string | null
  /** The only key anchoring may use (MB_ANCHOR_PUBKEY_PINNED), published outside the brain too. */
  pinned_key?: string | null
  /** Nothing is written or sent while the anchor wallet holds less (lamports; 0: no floor). */
  floor_lamports?: number
}

/** `GET /api/anchors` (mb-anchors/1). */
export type Anchors = {
  format: 'mb-anchors/1'
  network: string
  anchor_key: string | null
  /** `anchor_key` is the pinned one: anchoring refuses any other. */
  anchor_key_pinned?: boolean
  state: AnchorState
  pending_leaves: number
  batches: AnchorBatch[]
}

/** Where every leaf of a batch is published (`GET /api/anchors/<id>/leaves`, mb-anchor-leaves/1). */
export const leavesUrl = (id: number) => `/api/anchors/${Math.trunc(id)}/leaves`

// ---- for the view --------------------------------------------------------

/** A record as a person names it (RecordRef::parse) → "kind:ref", or why not. */
export function parseRecord(input: string): { record: string } | { error: string } {
  const s = rustTrim(input)
  const unknown = { error: 'Name a record as a journal number (1234), policy:<hash>, model:<hash>, memo:<id> or proposal:<id>.' }
  const at = s.indexOf(':')
  const k = at < 0 ? 'journal' : s.slice(0, at)
  let r = at < 0 ? s : s.slice(at + 1)
  if (!KINDS.includes(k as Kind)) return unknown
  if (k === 'policy' || k === 'model') {
    r = r.toLowerCase()
    return /^[0-9a-f]{64}$/.test(r) ? { record: `${k}:${r}` } : { error: `A ${k} is named by its 64-character hash.` }
  }
  if (k === 'community') {
    // The community edition's flags: community:screen.<id>, community:take.<id> or community:verdict.<id>.
    const dot = r.indexOf('.')
    const what = dot < 0 ? '' : r.slice(0, dot)
    const n = what === 'screen' || what === 'take' || what === 'verdict' ? rustInt(r.slice(dot + 1), false, U64) : null
    return n == null ? { error: 'A flag is named community:screen.<id>, community:take.<id> or community:verdict.<id>.' } : { record: `community:${what}.${n}` }
  }
  const n = rustInt(r, false, U64)
  if (n == null) return at < 0 ? unknown : { error: `A ${k} is named by its number.` }
  return { record: `${k}:${n}` }
}

/** Where a block explorer shows a transaction or an account. */
export function explorerUrl(what: 'tx' | 'address', id: string, network: string): string {
  const cluster = network === 'mainnet' ? '' : network === 'devnet' ? '?cluster=devnet' : `?cluster=custom`
  return `https://explorer.solana.com/${what}/${encodeURIComponent(id)}${cluster}`
}

export type CheckState = 'pass' | 'fail' | 'waiting' | 'not_run'
export type CheckRow = { id: string; label: string; state: CheckState }

const OFFLINE: { id: string; label: string; codes: Code[] }[] = [
  { id: 'read', label: 'The proof is complete and readable', codes: ['format', 'content'] },
  { id: 'leaf', label: "The record's bytes match its fingerprint in the batch", codes: ['leaf'] },
  { id: 'path', label: 'The fingerprint leads up to the batch’s root', codes: ['path'] },
  { id: 'memo', label: 'The batch’s note names that root', codes: ['memo'] },
]
const CHAIN: { id: string; label: string; codes: Code[] }[] = [
  { id: 'landed', label: 'The batch’s transaction is on Solana and succeeded', codes: ['not_landed', 'tx_failed'] },
  { id: 'signer', label: 'It is signed by this brain’s anchor key', codes: ['signer'] },
  { id: 'chain_memo', label: 'It carries the batch’s note, word for word', codes: ['chain_memo'] },
  { id: 'landing', label: 'It landed at the slot and time the proof says', codes: ['landing'] },
]

/** The checks in order, each passed, failed or not run yet. `offline` is
 * `check`'s outcome; `chain` is `checkChain`'s once the transaction was
 * fetched ('fetching' while it is; an Error if it couldn't be). */
export function checklist(offline: Outcome | null, chain: Outcome | 'fetching' | Error | null): CheckRow[] {
  const rows: CheckRow[] = []
  let failed = false
  const mark = (steps: typeof OFFLINE, o: Outcome | null) => {
    for (const s of steps) {
      let state: CheckState
      if (failed || !o) state = 'not_run'
      else if (!o.ok && s.codes.includes(o.code)) {
        state = 'fail'
        failed = true
      } else state = 'pass'
      rows.push({ id: s.id, label: s.label, state })
    }
  }
  mark(OFFLINE, offline)
  if (chain === 'fetching') {
    for (const s of CHAIN) rows.push({ id: s.id, label: s.label, state: failed ? 'not_run' : 'waiting' })
  } else if (chain instanceof Error) {
    for (const s of CHAIN) rows.push({ id: s.id, label: s.label, state: 'not_run' })
  } else {
    mark(CHAIN, chain)
  }
  return rows
}

/** What the committed bytes look like to a person: text (pretty JSON when
 * it is JSON) when they are readable UTF-8, else hex. */
export function contentPreview(b64: string): { kind: 'json' | 'text' | 'binary'; text: string; bytes: number } | null {
  const b = base64Strict(b64)
  if (!b) return null
  let s: string | null
  try {
    s = new TextDecoder('utf-8', { fatal: true }).decode(b)
  } catch {
    s = null
  }
  // eslint-disable-next-line no-control-regex
  if (s != null && !/[\x00-\x08\x0e-\x1f\x7f]/.test(s)) {
    try {
      const v: unknown = JSON.parse(s)
      if (typeof v === 'object' && v !== null) return { kind: 'json', text: JSON.stringify(v, null, 2), bytes: b.length }
    } catch {
      // Not JSON: plain text.
    }
    return { kind: 'text', text: s, bytes: b.length }
  }
  const h = hex(b)
  return { kind: 'binary', text: h.replace(/(.{2})/g, '$1 ').trim(), bytes: b.length }
}

/** Plain names for what a batch holds. */
export const KIND_NAMES: Record<Kind, [string, string]> = {
  journal: ['journal record', 'journal records'],
  policy: ['policy', 'policies'],
  model: ['model', 'models'],
  memo: ['memo', 'memos'],
  proposal: ['proposal', 'proposals'],
  community: ['flag', 'flags'],
}

/** A record name in words: "journal record 1234", "policy 4e68…08e9". */
export function recordName(record: string): string {
  const at = record.indexOf(':')
  const k = record.slice(0, at) as Kind
  const r = record.slice(at + 1)
  // A community flag: "the brain's check 12", "the brain's take 7".
  if (k === 'community')
    return r.startsWith('screen.') ? `the brain’s check ${r.slice(7)}` : r.startsWith('take.') ? `the brain’s take ${r.slice(5)}` : r.startsWith('verdict.') ? `the brain’s verdict at graduation ${r.slice(8)}` : `flag ${r}`
  const name = KIND_NAMES[k]?.[0] ?? k
  return `${name} ${r.length > 16 ? `${r.slice(0, 8)}…${r.slice(-4)}` : r}`
}
