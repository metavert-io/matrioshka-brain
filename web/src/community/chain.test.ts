// node --test src/community/chain.test.ts
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { Buffer } from 'node:buffer'
import { SolanaStakingClient } from '@streamflow/staking'
import { NONCES, STAKE_PROGRAM, TOKEN_2022, ataAddress, decodeStakeEntry, decodeStakePool, poolProblem, readHolder, rpc, stakeEntryAddress } from './chain.ts'
import * as fx from './fixtures.ts'
import { base58 } from './siws.ts'

const WALLET = '8SFqwqnq4whPhs8icwHA2hQg3hUoN1qrCLK1SBx3WKwe'
const NOW = Date.UTC(2026, 11, 16, 14, 0, 0)

test('stake-entry addresses match the real devnet entries from the staking test', () => {
  // pump-staking-devnet.md: holders C and A, nonce 0, in the 90 s tier pool.
  assert.equal(stakeEntryAddress('4eTTocBDAExQhiVZsKoK7sQfkgffZ55qDM8XqSGvxi5J', 'G4cTukYjX485ryFmabFRAJDXyoDiMQ2HvG4QDjchs1Rh', 0), 'ueHEEA6x4HW3aKfkaNEvYdZbFFmwpmHoytLGRuxsD5Y')
  assert.equal(stakeEntryAddress('4eTTocBDAExQhiVZsKoK7sQfkgffZ55qDM8XqSGvxi5J', '7PA2JVBLH6Dh55nygeCs3CNbZZViR1zoTDJziy8U8xzU', 0), '2TVaTVtjkAJ1mLnJ3aQCdjE1LWRxPL2gJQYYsiVqC41d')
})

test('the decoders agree with the SDK’s own IDL coder, field by field', () => {
  const client = new SolanaStakingClient({ clusterUrl: 'http://127.0.0.1:1', cluster: 'mainnet' as never })
  const entryBytes = fx.encodeEntry({ pool: fx.POOL30, authority: WALLET, nonce: 3, amountRaw: 250_000_000_000n, createdTs: 1_797_000_000, unstakeTs: 1_797_100_000 })
  const mine = decodeStakeEntry(entryBytes)!
  const sdk = client.decode('stakePoolProgram', 'stakeEntry', Buffer.from(entryBytes)) as Record<string, { toString(): string }>
  assert.equal(mine.nonce, Number(sdk.nonce))
  assert.equal(mine.stakePool, sdk.stakePool.toString())
  assert.equal(mine.authority, sdk.authority.toString())
  assert.equal(mine.amount.toString(), sdk.amount.toString())
  assert.equal(String(mine.createdTs), sdk.createdTs.toString())
  assert.equal(String(mine.closedTs), sdk.closedTs.toString())
  assert.equal(String(mine.unstakeTs), sdk.unstakeTs.toString())
  assert.equal(String(mine.duration), sdk.duration.toString())

  const poolBytes = fx.encodePool({ mint: fx.MINT, days: 90, totalStakeRaw: 5_100_000_000_000n, stakeMint: fx.POOL7, vault: fx.POOL30 })
  const p = decodeStakePool(poolBytes)!
  const sp = client.decode('stakePoolProgram', 'stakePool', Buffer.from(poolBytes)) as Record<string, { toString(): string }>
  assert.equal(p.mint, sp.mint.toString())
  assert.equal(p.vault, sp.vault.toString())
  assert.equal(p.stakeMint, sp.stakeMint.toString())
  assert.equal(p.totalStake.toString(), sp.totalStake.toString())
  assert.equal(String(p.unstakePeriod), sp.unstakePeriod.toString())
  assert.equal(String(p.minDuration), sp.minDuration.toString())
  assert.equal(String(p.maxDuration), sp.maxDuration.toString())
  assert.equal(String(p.freezeStakeMint), sp.freezeStakeMint.toString())
  assert.equal(p.unstakePeriod, 90 * 86400)
})

test('a pool is ours only if Streamflow owns it, it holds our token and its countdown is the tier’s', () => {
  const pool = decodeStakePool(fx.encodePool({ mint: fx.MINT, days: 30, totalStakeRaw: 0n, stakeMint: fx.POOL7, vault: fx.POOL90 }))
  const want = { mint: fx.MINT, days: 30, program: STAKE_PROGRAM }
  assert.equal(poolProblem({ owner: STAKE_PROGRAM, pool }, want), null)
  assert.match(poolProblem(null, want)!, /isn’t on chain/)
  assert.match(poolProblem({ owner: TOKEN_2022, pool }, want)!, /isn’t a Streamflow stake pool/)
  assert.match(poolProblem({ owner: STAKE_PROGRAM, pool }, { ...want, mint: fx.POOL7 })!, /different token/)
  assert.match(poolProblem({ owner: STAKE_PROGRAM, pool }, { ...want, days: 7 })!, /720 hours, not 7 days/)
})

/** A JSON-RPC stand-in over the fixture chain; records each request. */
function fakeRpc(accounts: Map<string, fx.ChainAccount>, script: number[] = []) {
  const calls: { method: string; params: unknown[] }[] = []
  const f = (async (_url: string, init: { body: string }) => {
    const status = script.shift() ?? 200
    const req = JSON.parse(init.body) as { method: string; params: unknown[] }
    calls.push(req)
    if (status !== 200) return new Response('busy', { status })
    const keys = req.params[0] as string[]
    const value = keys.map((k) => {
      const a = accounts.get(k)
      return a ? { data: [fx.toBase64(a.data), 'base64'], owner: a.owner, lamports: 1, executable: false } : null
    })
    return Response.json({ jsonrpc: '2.0', id: 1, result: { context: { slot: 389_300_000 }, value } })
  }) as unknown as typeof fetch
  return { f, calls }
}

test('one getMultipleAccounts call reads the pools, decimals, balance and the wallet’s entries', async () => {
  const { f, calls } = fakeRpc(fx.chain(WALLET, NOW))
  const h = await readHolder('http://rpc', { program: STAKE_PROGRAM, mint: fx.MINT, wallet: WALLET, pools: fx.POOLS }, f)
  assert.equal(calls.length, 1)
  assert.equal(calls[0].method, 'getMultipleAccounts')
  const keys = calls[0].params[0] as string[]
  assert.equal(keys.length, 3 + 2 + 3 * NONCES)
  assert.ok(keys.length <= 100)
  assert.equal(keys[4], ataAddress(WALLET, fx.MINT))
  assert.equal(h.slot, 389_300_000)
  assert.equal(h.decimals, 6)
  assert.equal(h.balanceRaw, 420_000_000_000n)
  assert.deepEqual(
    h.pools.map((p) => [p.days, p.problem, p.entries.map((e) => [e.nonce, Number(e.amount / 1_000_000n)]), p.freeNonce]),
    [
      [7, null, [[0, 100_000], [1, 50_000]], 2],
      [30, null, [[0, 250_000]], 1],
      [90, null, [[0, 500_000]], 1],
    ],
  )
  assert.equal(h.pools[0].pool?.unstakePeriod, 7 * 86400)
})

test('a closed entry is left out but still takes its nonce; a wrong pool is flagged', async () => {
  const accounts = fx.chain(WALLET, NOW, [
    { days: 7, address: fx.POOL7 },
    { days: 30, address: fx.POOL30, daysOnChain: 1 },
    { days: 90, address: fx.POOL90, mint: fx.TREASURY },
  ])
  accounts.set(stakeEntryAddress(fx.POOL90, WALLET, 1), {
    owner: STAKE_PROGRAM,
    data: fx.encodeEntry({ pool: fx.POOL90, authority: WALLET, nonce: 1, amountRaw: 5n, createdTs: 1, closedTs: 2 }),
  })
  const { f } = fakeRpc(accounts)
  const h = await readHolder('http://rpc', { program: STAKE_PROGRAM, mint: fx.MINT, wallet: WALLET, pools: fx.POOLS }, f)
  assert.match(h.pools[1].problem!, /24 hours, not 30 days/)
  assert.match(h.pools[2].problem!, /different token/)
  assert.equal(h.pools[2].entries.length, 1)
  assert.equal(h.pools[2].freeNonce, 2)
})

test('the RPC is retried when busy, and a refusal is said plainly', async () => {
  const { f, calls } = fakeRpc(fx.chain(WALLET, NOW), [429, 503])
  await readHolder('http://rpc', { program: STAKE_PROGRAM, mint: fx.MINT, wallet: WALLET, pools: fx.POOLS }, f)
  assert.equal(calls.length, 3)
  const busy = fakeRpc(new Map(), [429, 429, 429, 429])
  await assert.rejects(rpc('http://rpc', 'getMultipleAccounts', [[]], busy.f, [1, 1, 1]), /public RPC is busy/)
  const refused = fakeRpc(new Map(), [403])
  await assert.rejects(rpc('http://rpc', 'getMultipleAccounts', [[]], refused.f, [1]), /HTTP 403/)
  assert.equal(refused.calls.length, 1)
})

test('a JSON-RPC error keeps the node’s own message and isn’t retried', async () => {
  let calls = 0
  const answer = (body: unknown) =>
    (async () => {
      calls++
      return new Response(JSON.stringify(body), { status: 200, headers: { 'content-type': 'application/json' } })
    }) as unknown as typeof fetch
  await assert.rejects(
    rpc('http://rpc', 'getMultipleAccounts', [[]], answer({ jsonrpc: '2.0', id: 1, error: { code: -32602, message: 'Invalid param: WrongSize' } }), [1, 1, 1]),
    (e: Error) => e.message === 'Solana RPC: Invalid param: WrongSize (-32602)',
  )
  assert.equal(calls, 1, 'not retried')
  // A body that isn't JSON-RPC is retried, then said plainly.
  calls = 0
  const junk = (async () => {
    calls++
    return new Response('<html>', { status: 200 })
  }) as unknown as typeof fetch
  await assert.rejects(rpc('http://rpc', 'getMultipleAccounts', [[]], junk, [1, 1]), /Solana RPC: an unreadable answer/)
  assert.equal(calls, 3)
  // A network failure is retried, then its own words kept.
  calls = 0
  const down = (async () => {
    calls++
    throw new TypeError('fetch failed')
  }) as unknown as typeof fetch
  await assert.rejects(rpc('http://rpc', 'getMultipleAccounts', [[]], down, [1]), /Solana RPC: fetch failed/)
  assert.equal(calls, 2)
})

test('base58 matches Solana’s encoding', () => {
  assert.equal(base58(new Uint8Array(32).fill(21)), fx.POOL7)
  assert.equal(base58(new Uint8Array([0, 0, 1])), '112')
  assert.equal(base58(new Uint8Array(0)), '')
})
