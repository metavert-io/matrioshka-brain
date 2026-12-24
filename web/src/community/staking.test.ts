// node --test src/community/staking.test.ts
// The three transactions built with the real SDK against a local stand-in
// RPC serving the fixture chain (no network, no keys): each is decoded and
// checked against the program's IDL: program, discriminator, arguments,
// the Token-2022 program, our pool's vault and mints, the holder as signer.
import { test, before, after } from 'node:test'
import assert from 'node:assert/strict'
import { createServer, type Server } from 'node:http'
import { PublicKey, type MessageCompiledInstruction, type VersionedTransaction } from '@solana/web3.js'
import { ATA_PROGRAM, STAKE_PROGRAM, SYSTEM_PROGRAM, TOKEN_2022, ataAddress, stakeEntryAddress } from './chain.ts'
import { DISCRIMINATORS, buildStakingTx, type StakeContext } from './staking.ts'
import * as fx from './fixtures.ts'

const WALLET = '8SFqwqnq4whPhs8icwHA2hQg3hUoN1qrCLK1SBx3WKwe'
const NOW = Date.UTC(2026, 11, 16, 14, 0, 0)
const BLOCKHASH = 'EkSnNWid2cvwEVnVx9aBqawnmiCNiDgp3gUdkDPTKN1N'
const accounts = fx.chain(WALLET, NOW)
const methods: string[] = []
let server: Server
let url = ''

before(async () => {
  server = createServer((req, res) => {
    let body = ''
    req.on('data', (d) => (body += d))
    req.on('end', () => {
      const r = JSON.parse(body) as { id: number; method: string; params: unknown[] }
      methods.push(r.method)
      const acct = (k: string) => {
        const a = accounts.get(k)
        return a ? { data: [fx.toBase64(a.data), 'base64'], owner: a.owner, lamports: 1_000_000, executable: false, rentEpoch: 0, space: a.data.length } : null
      }
      const ctx = { slot: 389_300_000 }
      let result: unknown
      if (r.method === 'getAccountInfo') result = { context: ctx, value: acct(r.params[0] as string) }
      else if (r.method === 'getMultipleAccounts') result = { context: ctx, value: (r.params[0] as string[]).map(acct) }
      else if (r.method === 'getLatestBlockhash') result = { context: ctx, value: { blockhash: BLOCKHASH, lastValidBlockHeight: 400_000_000 } }
      res.setHeader('content-type', 'application/json')
      res.end(JSON.stringify(result === undefined ? { jsonrpc: '2.0', id: r.id, error: { code: -32601, message: `not mocked: ${r.method}` } } : { jsonrpc: '2.0', id: r.id, result }))
    })
  })
  await new Promise<void>((ok) => server.listen(0, '127.0.0.1', ok))
  const a = server.address()
  url = `http://127.0.0.1:${typeof a === 'object' && a ? a.port : 0}`
})
after(() => server.close())

const ctx = (): StakeContext => ({ rpc: url, network: 'mainnet', program: STAKE_PROGRAM, mint: fx.MINT, wallet: WALLET })

/** The instruction's accounts as addresses, with its program and data. */
function decode(tx: VersionedTransaction, ix: MessageCompiledInstruction) {
  const keys = tx.message.staticAccountKeys.map((k) => k.toBase58())
  return { program: keys[ix.programIdIndex], accounts: ix.accountKeyIndexes.map((i) => keys[i]), data: Buffer.from(ix.data) }
}

const isSigner = (tx: VersionedTransaction, addr: string) => tx.message.staticAccountKeys.findIndex((k) => k.toBase58() === addr) < tx.message.header.numRequiredSignatures

test('stake: the SDK’s instruction, Token-2022, our pool’s vault and mints, the amount in raw units', async () => {
  const b = await buildStakingTx({ kind: 'stake', pool: fx.POOL30, days: 30, nonce: 1, amountRaw: 250_000_000_000n, duration: 1 }, ctx())
  assert.equal(b.blockhash, BLOCKHASH)
  assert.equal(b.tx.message.recentBlockhash, BLOCKHASH)
  assert.equal(b.tx.message.staticAccountKeys[0].toBase58(), WALLET, 'the holder pays')
  assert.equal(b.tx.message.header.numRequiredSignatures, 1, 'only the holder signs')
  assert.equal(b.tx.message.compiledInstructions.length, 2)
  const [open, ix] = b.tx.message.compiledInstructions.map((i) => decode(b.tx, i))
  assert.equal(ix.program, STAKE_PROGRAM)
  assert.deepEqual([...ix.data.subarray(0, 8)], DISCRIMINATORS.stake)
  assert.equal(ix.data.readUInt32LE(8), 1, 'nonce')
  assert.equal(ix.data.readBigUInt64LE(12), 250_000_000_000n, 'amount')
  assert.equal(ix.data.readBigUInt64LE(20), 1n, 'duration')
  // IDL order: stake_pool, stake_entry, from, vault, to, payer, authority, mint, stake_mint, rent_sponsor, token_program, system_program.
  const [pool, entry, from, vault, to, payer, authority, mint, stakeMint, , tokenProgram] = ix.accounts
  const p = (await import('./chain.ts')).decodeStakePool(accounts.get(fx.POOL30)!.data)!
  assert.equal(pool, fx.POOL30)
  assert.equal(entry, stakeEntryAddress(fx.POOL30, WALLET, 1))
  assert.equal(from, ataAddress(WALLET, fx.MINT))
  assert.equal(vault, p.vault)
  assert.equal(to, ataAddress(WALLET, p.stakeMint))
  assert.equal(payer, WALLET)
  assert.equal(authority, WALLET)
  assert.equal(mint, fx.MINT)
  assert.equal(stakeMint, p.stakeMint)
  assert.equal(tokenProgram, TOKEN_2022)
  assert.ok(isSigner(b.tx, WALLET))
  // First, the receipt account the program needs (`to`), opened if missing:
  // a holder's first stake in a pool failed without it on devnet.
  assert.equal(open.program, ATA_PROGRAM)
  assert.deepEqual([...open.data], [1], 'CreateIdempotent')
  assert.deepEqual(open.accounts, [WALLET, to, WALLET, p.stakeMint, SYSTEM_PROGRAM, TOKEN_2022])
})

test('request unstake: built from the SDK’s IDL; it moves nothing and needs only the holder', async () => {
  const b = await buildStakingTx({ kind: 'request', pool: fx.POOL7, days: 7, nonce: 0 }, ctx())
  const ix = decode(b.tx, b.tx.message.compiledInstructions[0])
  assert.equal(ix.program, STAKE_PROGRAM)
  assert.deepEqual([...ix.data], DISCRIMINATORS.request_unstake)
  assert.deepEqual(ix.accounts, [fx.POOL7, stakeEntryAddress(fx.POOL7, WALLET, 0), WALLET])
  assert.equal(b.tx.message.header.numRequiredSignatures, 1)
})

test('unstake: opens the holder’s token account if needed, then withdraws and closes the entry', async () => {
  const b = await buildStakingTx({ kind: 'unstake', pool: fx.POOL7, days: 7, nonce: 1 }, ctx())
  const [ata, un] = b.tx.message.compiledInstructions.map((i) => decode(b.tx, i))
  assert.equal(ata.program, ATA_PROGRAM)
  assert.deepEqual([...ata.data], [1], 'CreateIdempotent')
  assert.equal(ata.accounts[1], ataAddress(WALLET, fx.MINT))
  assert.equal(ata.accounts[5], TOKEN_2022)
  assert.equal(un.program, STAKE_PROGRAM)
  assert.deepEqual([...un.data.subarray(0, 8)], DISCRIMINATORS.unstake)
  assert.deepEqual([...un.data.subarray(8)], [1, 1], 'should_close = Some(true)')
  // IDL order: stake_pool, stake_entry, from, vault, to, authority, mint, stake_mint, rent_sponsor, token_program.
  const p = (await import('./chain.ts')).decodeStakePool(accounts.get(fx.POOL7)!.data)!
  assert.equal(un.accounts[0], fx.POOL7)
  assert.equal(un.accounts[1], stakeEntryAddress(fx.POOL7, WALLET, 1))
  assert.equal(un.accounts[2], ataAddress(WALLET, p.stakeMint))
  assert.equal(un.accounts[3], p.vault)
  assert.equal(un.accounts[4], ataAddress(WALLET, fx.MINT))
  assert.equal(un.accounts[5], WALLET)
  assert.equal(un.accounts[9], TOKEN_2022)
  assert.equal(b.tx.message.header.numRequiredSignatures, 1)
  assert.ok(new PublicKey(un.accounts[8]))
})

test('the builders read only accounts and a blockhash', () => {
  assert.ok(methods.length > 0)
  assert.ok(methods.every((m) => ['getAccountInfo', 'getMultipleAccounts', 'getLatestBlockhash'].includes(m)), methods.join(','))
})
