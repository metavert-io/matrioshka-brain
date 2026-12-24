// node --test src/proofs.test.ts (Node strips the types; crypto.subtle is global).
// The browser's proof checks against crates/anchor/vectors.json, the same
// vectors the Rust crate and scripts/verify_anchor.py test against.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import {
  base58Decode,
  base58Encode,
  base64Strict,
  check,
  checkChain,
  checkKey,
  checklist,
  contentPreview,
  explorerUrl,
  fetchTx,
  fold,
  hex,
  hostOf,
  leafHash,
  leavesUrl,
  MAX_TX_VERSION,
  MEMO_PROGRAM,
  memoText,
  MESSAGES,
  parseMemo,
  parseRecord,
  parseTransaction,
  pathOf,
  PUBLIC_RPC,
  recordName,
  rootOf,
  rustTrim,
  unhex,
  type ChainTx,
  type Code,
  type Proof,
} from './proofs.ts'
import * as fx from './proofsFixtures.ts'

type Vectors = {
  leaves: { kind: string; ref: string; content: string; leaf: string }[]
  trees: { leaves: string[]; root: string; paths: { side: 'left' | 'right'; hash: string }[][] }[]
  memos: { root: string; batch: number; count: number; text: string }[]
  proof: Record<string, unknown>
  tx: ChainTx
  bad: { proof: Record<string, unknown>; tx: ChainTx | null; error: Code }[]
}
const V = JSON.parse(readFileSync(new URL('../../crates/anchor/vectors.json', import.meta.url), 'utf8')) as Vectors
const fromHex = (h: string) => Uint8Array.from(h.match(/../g)!.map((x) => parseInt(x, 16)))

test('leaves match the vectors', async () => {
  for (const l of V.leaves) {
    const c = base64Strict(l.content)
    assert.ok(c, l.kind)
    assert.equal(hex(await leafHash(l.kind, l.ref, c)), l.leaf, l.kind)
  }
})

test('trees: roots, paths, and every path folds to the root', async () => {
  for (const t of V.trees) {
    const leaves = t.leaves.map(fromHex)
    assert.equal(hex((await rootOf(leaves))!), t.root)
    for (let i = 0; i < leaves.length; i++) {
      assert.deepEqual(await pathOf(leaves, i), t.paths[i], `leaf ${i} of ${leaves.length}`)
      assert.equal(hex((await fold(leaves[i], t.paths[i]))!), t.root)
    }
  }
  assert.equal(await rootOf([]), null)
})

test('memos round trip; strangers are refused', () => {
  for (const m of V.memos) {
    const r = fromHex(m.root)
    assert.equal(memoText(r, m.batch, m.count), m.text)
    const p = parseMemo(m.text)!
    assert.deepEqual([hex(p.root), p.batch, p.count], [m.root, BigInt(m.batch), BigInt(m.count)])
    assert.equal(parseMemo(`${m.text} extra`), null)
    assert.equal(parseMemo(m.text.replace('mb-anchor/1', 'mb-anchor/2')), null)
    assert.equal(parseMemo(m.text.replace(' ', '  ')), null)
  }
  assert.equal(parseMemo('hello'), null)
})

test('the good proof verifies, offline and against its transaction', async () => {
  assert.deepEqual(await check(V.proof), { ok: true })
  assert.deepEqual(await checkChain(V.proof, V.tx), { ok: true })
})

test('every tampered proof fails with its code and message', async () => {
  assert.equal(V.bad.length, 16)
  assert.deepEqual(new Set(V.bad.map((b) => b.error)), new Set(Object.keys(MESSAGES)))
  for (const b of V.bad) {
    const got = b.tx ? await checkChain(b.proof, b.tx) : await check(b.proof)
    assert.deepEqual(got, { ok: false, code: b.error, message: MESSAGES[b.error] }, b.error)
  }
})

test('the fixtures are the vectors’ proof', async () => {
  const { landing: _l, ...want } = V.proof
  assert.deepEqual({ ...fx.vectorProof }, want)
  assert.deepEqual(await check(fx.proof), { ok: true })
  assert.deepEqual(await check(fx.tampered), { ok: false, code: 'leaf', message: MESSAGES.leaf })
})

test('like the Rust crate: strict base64, unhex, numbers, whitespace, shapes', async () => {
  assert.deepEqual(base64Strict('QQ=='), new Uint8Array([65]))
  assert.deepEqual(base64Strict(''), new Uint8Array([]))
  for (const bad of ['QR==', 'QQ', 'QQ=', 'Q Q==', 'QQ==\n', '-_==', '====', 'QQ==QQ==']) assert.equal(base64Strict(bad), null, bad)
  assert.deepEqual(unhex('AB'.repeat(32)), new Uint8Array(32).fill(0xab))
  assert.deepEqual(unhex('+a' + '00'.repeat(31))?.[0], 10)
  for (const bad of ['ab'.repeat(31), 'zz' + '00'.repeat(31), '-a' + '00'.repeat(31), 'é'.repeat(64), 5]) assert.equal(unhex(bad), null, String(bad))
  const r = 'ab'.repeat(32)
  assert.equal(parseMemo(`mb-anchor/1 ${r} +9 +5`)?.batch, 9n)
  assert.equal(parseMemo(`mb-anchor/1 ${r} -9 5`)?.batch, -9n)
  assert.equal(parseMemo(`　mb-anchor/1 ${r} 9 5\n`)?.count, 5n)
  for (const bad of [`mb-anchor/1 ${r} 9 -5`, `mb-anchor/1 ${r} 9_0 5`, `mb-anchor/1 ${r} 9 ${2n ** 64n}`, `mb-anchor/1 ${r} ${2n ** 63n} 5`, `﻿mb-anchor/1 ${r} 9 5`])
    assert.equal(parseMemo(bad), null, bad)
  assert.equal(rustTrim('\u0085 x 　'), 'x')
  assert.equal(rustTrim('﻿x'), '﻿x')
  for (const change of [{ kind: 'thing' }, { index: -1 }, { count: 5.5 }, { batch: true }, { path: [{ side: 'up', hash: '00'.repeat(32) }] }, { landing: { slot: 1 } }, { anchor_key: 7 }, { anchor_key: null }])
    assert.equal(((await check({ ...V.proof, ...change })) as { code: string }).code, 'format', JSON.stringify(change))
  assert.deepEqual(await check({ ...V.proof, extra: 1 }), { ok: true })
  assert.equal(((await check({ ...V.proof, content: 'cmVjb3JkIDI' })) as { code: string }).code, 'content')
})

test('base58', () => {
  for (const b of [new Uint8Array([]), new Uint8Array([0]), new Uint8Array([0, 0, 1]), Uint8Array.from({ length: 64 }, (_, i) => i)])
    assert.deepEqual(base58Decode(base58Encode(b)), b)
  assert.equal(base58Encode(new TextEncoder().encode('hello world')), 'StV1DL6CwTryKyV')
  assert.equal(base58Decode(MEMO_PROGRAM).length, 32)
  assert.throws(() => base58Decode('0OIl'))
})

test('a getTransaction reply: memos from the Memo program, signers, success', async () => {
  const tx = parseTransaction(fx.getTransaction(fx.proof.memo))!
  assert.deepEqual(tx.memos, [fx.proof.memo])
  assert.equal(tx.succeeded, true)
  assert.deepEqual(tx.signers, [fx.ANCHOR_KEY])
  assert.deepEqual(await checkChain(fx.proof, tx), { ok: true })
  assert.equal(parseTransaction(null), null)
  assert.throws(() => parseTransaction({ transaction: { message: {} } }))

  const failed = parseTransaction(fx.getTransaction(fx.proof.memo, { err: { InstructionError: [2, 'InvalidInstructionData'] } }))!
  assert.equal(((await checkChain(fx.proof, failed)) as { code: string }).code, 'tx_failed')
  const other = parseTransaction(fx.getTransaction(fx.proof.memo, { signer: 'Someone1111111111111111111111111111111111111' }))!
  assert.equal(((await checkChain(fx.proof, other)) as { code: string }).code, 'signer')
  const wrongMemo = parseTransaction(fx.getTransaction(memoText(new Uint8Array(32), 9, 5)))!
  assert.equal(((await checkChain(fx.proof, wrongMemo)) as { code: string }).code, 'chain_memo')
  // The slot and time come from the chain; a proof claiming others fails.
  assert.deepEqual([tx.slot, tx.block_time], [fx.proof.landing!.slot, fx.proof.landing!.block_time])
  const later = parseTransaction(fx.getTransaction(fx.proof.memo, { slot: fx.proof.landing!.slot + 1 }))!
  assert.equal(((await checkChain(fx.proof, later)) as { code: string }).code, 'landing')
  const otherTime = parseTransaction(fx.getTransaction(fx.proof.memo, { blockTime: 1 }))!
  assert.equal(((await checkChain(fx.proof, otherTime)) as { code: string }).code, 'landing')
  assert.deepEqual(await checkChain(fx.proof, { ...tx, block_time: null }), { ok: true })
  // The log line alone isn't a memo: the instruction must be the Memo program's.
  const r = fx.getTransaction(fx.proof.memo)
  r.transaction.message.accountKeys[2] = 'Memo1UhkJRfHyvLMcVucJwxXeuD728EqVDDwQDxFMNo'
  assert.deepEqual(parseTransaction(r)!.memos, [])
})

test('the anchor key is required and can be checked against a trusted one; localnet has a default RPC', async () => {
  const { anchor_key: _k, ...noKey } = fx.proof
  assert.equal(((await check(noKey)) as { code: string }).code, 'format')
  assert.deepEqual(checkKey(fx.proof, fx.ANCHOR_KEY), { ok: true })
  assert.deepEqual(checkKey(fx.proof, ` ${fx.ANCHOR_KEY}\n`), { ok: true })
  assert.deepEqual(checkKey(fx.proof as Proof, 'Someone1111111111111111111111111111111111111'), { ok: false, code: 'signer', message: MESSAGES.signer })
  assert.equal(PUBLIC_RPC.localnet, 'http://127.0.0.1:8899')
})

test('fetchTx asks getTransaction the right way and reads the reply', async () => {
  const seen: { url: string; body: unknown }[] = []
  const reply = (status: number, body: unknown): typeof fetch =>
    (async (url: string, init: RequestInit) => {
      seen.push({ url, body: JSON.parse(String(init.body)) })
      return new Response(JSON.stringify(body), { status })
    }) as unknown as typeof fetch
  const url = 'https://rpc.example/?api-key=sekrit'
  const tx = await fetchTx(url, fx.SIGNATURE, reply(200, { jsonrpc: '2.0', id: 1, result: fx.getTransaction(fx.proof.memo) }))
  assert.deepEqual(tx?.memos, [fx.proof.memo])
  assert.deepEqual(seen[0].body, {
    jsonrpc: '2.0',
    id: 1,
    method: 'getTransaction',
    params: [fx.SIGNATURE, { encoding: 'json', maxSupportedTransactionVersion: 1, commitment: 'confirmed' }],
  })
  assert.equal(await fetchTx(url, fx.SIGNATURE, reply(200, { jsonrpc: '2.0', id: 1, result: null })), null)
  await assert.rejects(fetchTx(url, fx.SIGNATURE, reply(200, { jsonrpc: '2.0', id: 1, error: { code: -32005, message: 'Node is behind' } })), /refused: Node is behind/)
  await assert.rejects(fetchTx(url, fx.SIGNATURE, reply(429, {})), /limiting requests/)
  // The URL's key never reaches what a person reads.
  await assert.rejects(fetchTx(url, fx.SIGNATURE, reply(500, {})), (e: Error) => !e.message.includes('sekrit') && e.message.includes('rpc.example'))
  assert.equal(hostOf(url), 'rpc.example')
})

// Mainnet carries version-1 transactions (SIMD-0385). A node refuses one to
// a request asking for less (error -32015), so an anchor sent as version 1
// could only be verified when fetchTx asks for version 1.
const V1_REPLY = JSON.parse(readFileSync(new URL('../../crates/fakes/fixtures/v1-tx-38h8nMuJ.json', import.meta.url), 'utf8')) as { result: Record<string, unknown> }

test('version-1 replies read like any other', async () => {
  assert.equal(MAX_TX_VERSION, 1)
  // An anchor sent as version 1: its memo, signer, slot and time; verified.
  const v1 = fx.getTransaction(fx.proof.memo, { version: 1 })
  assert.equal(v1.version, 1)
  // Shaped as a real answer: one balance per account, before and after,
  // as on the recorded mainnet one.
  const recorded = V1_REPLY.result as { meta: { preBalances: unknown[]; postBalances: unknown[] }; transaction: { message: { accountKeys: unknown[] } } }
  for (const t of [v1, recorded]) {
    assert.equal(t.meta.preBalances.length, t.transaction.message.accountKeys.length)
    assert.equal(t.meta.postBalances.length, t.transaction.message.accountKeys.length)
  }
  assert.deepEqual([v1.meta.preBalances, v1.meta.postBalances], [[50_000_000, 521_498_880], [49_994_700, 521_498_880]])
  const tx = parseTransaction(v1)!
  assert.deepEqual(tx.memos, [fx.proof.memo])
  assert.deepEqual(tx.signers, [fx.ANCHOR_KEY])
  assert.deepEqual(await checkChain(fx.proof, tx), { ok: true })
  // The recorded mainnet one (no memo; two signers, the fee payer first).
  const real = parseTransaction(V1_REPLY.result)!
  assert.deepEqual(real.memos, [])
  assert.equal(real.succeeded, true)
  assert.deepEqual(real.signers, ['AgmLJBMDCqWynYnQiPCuj9ewsNNsBJXyzoUhD9LJzN51', '5AqFhRZjNxvh36V1g16e34K9XrDg66uhYCzaAB2sQr5R'])
  assert.deepEqual([real.slot, real.block_time], [483_927_909, 1_797_797_060])
  // fetchTx against an RPC that answers as a node does.
  const node = (async (_url: string, init: RequestInit) => {
    const max = (JSON.parse(String(init.body)) as { params: [string, { maxSupportedTransactionVersion?: number }] }).params[1].maxSupportedTransactionVersion
    const body =
      max === undefined || max < 1
        ? { jsonrpc: '2.0', id: 1, error: { code: -32015, message: 'Transaction version (1) is not supported by the requesting client.' } }
        : { jsonrpc: '2.0', id: 1, result: v1 }
    return new Response(JSON.stringify(body), { status: 200 })
  }) as unknown as typeof fetch
  const got = await fetchTx('https://rpc.example', fx.SIGNATURE, node)
  assert.deepEqual(got?.memos, [fx.proof.memo])
})

test('the checklist says which check passed or failed', () => {
  const states = (rows: ReturnType<typeof checklist>) => rows.map((r) => `${r.id}:${r.state}`).join(' ')
  assert.equal(states(checklist(null, null)), 'read:not_run leaf:not_run path:not_run memo:not_run landed:not_run signer:not_run chain_memo:not_run landing:not_run')
  assert.equal(states(checklist({ ok: true }, null)), 'read:pass leaf:pass path:pass memo:pass landed:not_run signer:not_run chain_memo:not_run landing:not_run')
  assert.equal(states(checklist({ ok: true }, 'fetching')), 'read:pass leaf:pass path:pass memo:pass landed:waiting signer:waiting chain_memo:waiting landing:waiting')
  assert.equal(states(checklist({ ok: true }, { ok: true })), 'read:pass leaf:pass path:pass memo:pass landed:pass signer:pass chain_memo:pass landing:pass')
  assert.equal(
    states(checklist({ ok: false, code: 'leaf', message: '' }, null)),
    'read:pass leaf:fail path:not_run memo:not_run landed:not_run signer:not_run chain_memo:not_run landing:not_run',
  )
  assert.equal(
    states(checklist({ ok: true }, { ok: false, code: 'signer', message: '' })),
    'read:pass leaf:pass path:pass memo:pass landed:pass signer:fail chain_memo:not_run landing:not_run',
  )
  assert.equal(
    states(checklist({ ok: true }, { ok: false, code: 'landing', message: '' })),
    'read:pass leaf:pass path:pass memo:pass landed:pass signer:pass chain_memo:pass landing:fail',
  )
  assert.equal(states(checklist({ ok: true }, new Error('down'))).endsWith('landed:not_run signer:not_run chain_memo:not_run landing:not_run'), true)
})

test('record names, as RecordRef::parse reads them', () => {
  assert.deepEqual(parseRecord('1234'), { record: 'journal:1234' })
  assert.deepEqual(parseRecord('journal:0042'), { record: 'journal:42' })
  assert.deepEqual(parseRecord(`policy:${'AB'.repeat(32)}`), { record: `policy:${'ab'.repeat(32)}` })
  assert.deepEqual(parseRecord(' memo:7 '), { record: 'memo:7' })
  assert.match((parseRecord('model:abc') as { error: string }).error, /64-character hash/)
  assert.match((parseRecord('proposal:x') as { error: string }).error, /number/)
  assert.match((parseRecord('thing:1') as { error: string }).error, /Name a record/)
  assert.match((parseRecord('x') as { error: string }).error, /Name a record/)
  assert.equal(recordName('journal:102'), 'journal record 102')
  assert.equal(recordName(`policy:${'ab'.repeat(32)}`), 'policy abababab…abab')
  // The community edition's flags.
  assert.deepEqual(parseRecord('community:screen.0012'), { record: 'community:screen.12' })
  assert.deepEqual(parseRecord(' community:take.7 '), { record: 'community:take.7' })
  assert.deepEqual(parseRecord('community:verdict.003'), { record: 'community:verdict.3' })
  for (const bad of ['community:12', 'community:screen', 'community:screen.x', 'community:memo.1', 'community:screen.-1'])
    assert.match((parseRecord(bad) as { error: string }).error, /community:screen/, bad)
  assert.equal(recordName('community:screen.12'), 'the brain’s check 12')
  assert.equal(recordName('community:take.7'), 'the brain’s take 7')
  assert.equal(recordName('community:verdict.3'), 'the brain’s verdict at graduation 3')
})

test('content as a person reads it; Explorer links per network', () => {
  assert.deepEqual(contentPreview('cmVjb3JkIDI='), { kind: 'text', text: 'record 2', bytes: 8 })
  assert.equal(contentPreview(V.leaves[3].content)?.kind, 'json')
  assert.equal(contentPreview(V.leaves[2].content)?.kind, 'binary')
  assert.equal(contentPreview('***'), null)
  assert.equal(explorerUrl('tx', 'abc', 'mainnet'), 'https://explorer.solana.com/tx/abc')
  assert.equal(explorerUrl('address', 'abc', 'devnet'), 'https://explorer.solana.com/address/abc?cluster=devnet')
})

test('every batch\u2019s leaves are published at one address, the batch a whole number', () => {
  assert.equal(leavesUrl(9), '/api/anchors/9/leaves')
  assert.equal(leavesUrl(9.7), '/api/anchors/9/leaves')
})
