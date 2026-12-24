// What the stake panel reads from Solana for a connected wallet: our three
// Streamflow pools (checked: they hold MATRIOSHKA and their countdown is the
// tier's, read from chain, never taken from config), the token's decimals,
// the wallet's token account, and the wallet's stake entries in each pool.
// All of it in ONE getMultipleAccounts call: a wallet's entries sit at known
// addresses (seeds "stake-entry", pool, wallet, nonce), so no
// getProgramAccounts, which public RPCs throttle.
//
// Layouts (little-endian) from pump-staking-devnet.md, checked against the
// SDK's IDL coder in chain.test.ts.
import { PublicKey } from '@solana/web3.js'

export const STAKE_PROGRAM = 'STAKEvGqQTtzJZH6BWDcbpzXXn2BBerPAgQ3EGLN2GH'
export const TOKEN_2022 = 'TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb'
export const ATA_PROGRAM = 'ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL'
export const SYSTEM_PROGRAM = '11111111111111111111111111111111'

export const ENTRY_DISCRIMINATOR = [187, 127, 9, 35, 155, 68, 86, 40]
export const POOL_DISCRIMINATOR = [121, 34, 206, 21, 79, 127, 255, 28]
export const ENTRY_SIZE = 224
export const POOL_SIZE = 296

/** Entries looked up per pool (nonces 0..N-1). 3 pools × 30 + 5 = 95 keys,
 * under getMultipleAccounts' 100. */
export const NONCES = 30

export type PoolAccount = {
  mint: string
  creator: string
  authority: string
  maxWeight: bigint
  minDuration: number
  maxDuration: number
  vault: string
  stakeMint: string
  totalStake: bigint
  freezeStakeMint: boolean
  unstakePeriod: number
  autoUnstake: boolean
}

export type EntryAccount = {
  nonce: number
  stakePool: string
  payer: string
  authority: string
  amount: bigint
  duration: number
  createdTs: number
  closedTs: number
  unstakeTs: number
}

const same = (b: Uint8Array, d: number[]) => d.every((x, i) => b[i] === x)
const key = (b: Uint8Array, at: number) => new PublicKey(b.slice(at, at + 32)).toBase58()

export function decodeStakePool(b: Uint8Array): PoolAccount | null {
  if (b.length < 254 || !same(b, POOL_DISCRIMINATOR)) return null
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength)
  const u64 = (at: number) => v.getBigUint64(at, true)
  return {
    mint: key(b, 10),
    creator: key(b, 42),
    authority: key(b, 74),
    maxWeight: u64(114),
    minDuration: Number(u64(122)),
    maxDuration: Number(u64(130)),
    vault: key(b, 139),
    stakeMint: key(b, 171),
    totalStake: u64(203),
    freezeStakeMint: b[227] === 1,
    unstakePeriod: Number(u64(228)),
    autoUnstake: b[253] === 1,
  }
}

export function decodeStakeEntry(b: Uint8Array): EntryAccount | null {
  if (b.length !== ENTRY_SIZE || !same(b, ENTRY_DISCRIMINATOR)) return null
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength)
  const u64 = (at: number) => v.getBigUint64(at, true)
  return {
    nonce: v.getUint32(8, true),
    stakePool: key(b, 12),
    payer: key(b, 44),
    authority: key(b, 76),
    amount: u64(108),
    duration: Number(u64(116)),
    createdTs: Number(u64(140)),
    closedTs: Number(u64(148)),
    unstakeTs: Number(u64(172)),
  }
}

/** A mint's decimals (classic and Token-2022 share the base layout). */
export const decodeMintDecimals = (b: Uint8Array): number | null => (b.length >= 82 ? b[44] : null)

/** A token account's balance in raw units. */
export function decodeTokenAmount(b: Uint8Array): bigint | null {
  if (b.length < 72) return null
  return new DataView(b.buffer, b.byteOffset, b.byteLength).getBigUint64(64, true)
}

export function stakeEntryAddress(pool: string, wallet: string, nonce: number, program = STAKE_PROGRAM): string {
  const n = new Uint8Array(4)
  new DataView(n.buffer).setUint32(0, nonce, true)
  return PublicKey.findProgramAddressSync([new TextEncoder().encode('stake-entry'), new PublicKey(pool).toBytes(), new PublicKey(wallet).toBytes(), n], new PublicKey(program))[0].toBase58()
}

export function ataAddress(wallet: string, mint: string, tokenProgram = TOKEN_2022): string {
  return PublicKey.findProgramAddressSync([new PublicKey(wallet).toBytes(), new PublicKey(tokenProgram).toBytes(), new PublicKey(mint).toBytes()], new PublicKey(ATA_PROGRAM))[0].toBase58()
}

/** What's wrong with a pool, in words, or null when it is ours: owned by
 * Streamflow's program, holding our token, with the tier's countdown. */
export function poolProblem(acct: { owner: string; pool: PoolAccount | null } | null, want: { mint: string; days: number; program: string }): string | null {
  if (!acct) return 'This pool isn’t on chain.'
  if (acct.owner !== want.program || !acct.pool) return 'This address isn’t a Streamflow stake pool.'
  if (acct.pool.mint !== want.mint) return 'This pool holds a different token.'
  if (acct.pool.unstakePeriod !== want.days * 86_400) return `This pool’s countdown is ${Math.round(acct.pool.unstakePeriod / 3600)} hours, not ${want.days} days.`
  return null
}

export type ChainPool = {
  days: number
  address: string
  pool: PoolAccount | null
  problem: string | null
  /** The wallet's open entries in this pool (closed ones are left out). */
  entries: (EntryAccount & { address: string })[]
  /** The lowest nonce with no entry, for a new stake (null: all taken). */
  freeNonce: number | null
}

export type HolderChain = { slot: number; decimals: number; balanceRaw: bigint; pools: ChainPool[] }

type RpcAccount = { data: [string, string]; owner: string } | null
type Fetch = typeof fetch

const b64 = (s: string) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0))

/** The node answered with a JSON-RPC error: final, not retried. */
class RpcAnswer extends Error {}

/** One JSON-RPC call, retried on 429, 5xx and network failures with
 * backoff. A JSON-RPC error (HTTP 200 with `error`) is the node's answer, so
 * it is not retried and its own message is kept. */
export async function rpc<T>(url: string, method: string, params: unknown[], f: Fetch = fetch, waits = [400, 1200, 3000]): Promise<T> {
  for (let attempt = 0; ; attempt++) {
    let status = 0
    let failed = ''
    try {
      const r = await f(url, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ jsonrpc: '2.0', id: 1, method, params }) })
      status = r.status
      if (r.ok) {
        const v = (await r.json().catch(() => null)) as { result?: T; error?: { code?: number; message?: string } } | null
        if (v?.error) throw new RpcAnswer(`Solana RPC: ${v.error.message || 'error'}${v.error.code != null ? ` (${v.error.code})` : ''}`)
        if (v && 'result' in v) return v.result as T
        failed = 'an unreadable answer'
      }
    } catch (e) {
      if (e instanceof RpcAnswer) throw e
      failed = (e as Error).message || 'the network failed'
    }
    if (status && !failed && status !== 429 && status < 500) throw new Error(`Solana RPC: HTTP ${status}`)
    if (attempt >= waits.length)
      throw new Error(status === 429 ? 'Solana’s public RPC is busy (HTTP 429); try again in a minute.' : failed ? `Solana RPC: ${failed}` : `Solana RPC: HTTP ${status}`)
    await new Promise((ok) => setTimeout(ok, waits[attempt]))
  }
}

/** Reads the pools, decimals, the wallet's token account and its entries. */
export async function readHolder(
  url: string,
  a: { program: string; mint: string; wallet: string; pools: { days: number; address: string }[] },
  f: Fetch = fetch,
): Promise<HolderChain> {
  const ata = ataAddress(a.wallet, a.mint)
  const entryKeys = a.pools.map((p) => Array.from({ length: NONCES }, (_, n) => stakeEntryAddress(p.address, a.wallet, n, a.program)))
  const keys = [...a.pools.map((p) => p.address), a.mint, ata, ...entryKeys.flat()]
  const res = await rpc<{ context: { slot: number }; value: RpcAccount[] }>(url, 'getMultipleAccounts', [keys, { encoding: 'base64', commitment: 'confirmed' }], f)
  const v = res.value
  const np = a.pools.length
  const mintAcct = v[np]
  const decimals = mintAcct ? (decodeMintDecimals(b64(mintAcct.data[0])) ?? 6) : 6
  const ataAcct = v[np + 1]
  const balanceRaw = ataAcct ? (decodeTokenAmount(b64(ataAcct.data[0])) ?? 0n) : 0n
  const pools = a.pools.map((p, i): ChainPool => {
    const raw = v[i]
    const pool = raw && raw.owner === a.program ? decodeStakePool(b64(raw.data[0])) : null
    const problem = poolProblem(raw ? { owner: raw.owner, pool } : null, { mint: a.mint, days: p.days, program: a.program })
    const slots = v.slice(np + 2 + i * NONCES, np + 2 + (i + 1) * NONCES)
    const entries: ChainPool['entries'] = []
    let freeNonce: number | null = null
    slots.forEach((s, n) => {
      if (!s) {
        if (freeNonce == null) freeNonce = n
        return
      }
      const e = s.owner === a.program ? decodeStakeEntry(b64(s.data[0])) : null
      if (e && e.closedTs === 0 && e.authority === a.wallet && e.stakePool === p.address) entries.push({ ...e, address: entryKeys[i][n] })
    })
    return { days: p.days, address: p.address, pool, problem, entries, freeNonce }
  })
  return { slot: res.context.slot, decimals, balanceRaw, pools }
}

/** Waits until Solana reports the signature confirmed (or failed). */
export async function waitForSignature(url: string, signature: string, f: Fetch = fetch, tries = 30, every = 2000): Promise<'confirmed' | 'failed' | 'unknown'> {
  for (let i = 0; i < tries; i++) {
    const r = await rpc<{ value: ({ err: unknown; confirmationStatus?: string } | null)[] }>(url, 'getSignatureStatuses', [[signature]], f).catch(() => null)
    const s = r?.value?.[0]
    if (s?.err) return 'failed'
    if (s && (s.confirmationStatus === 'confirmed' || s.confirmationStatus === 'finalized')) return 'confirmed'
    await new Promise((ok) => setTimeout(ok, every))
  }
  return 'unknown'
}
