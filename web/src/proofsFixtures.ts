// Fixtures for the Proofs view: the brain's /api/anchors and /api/proofs
// answers, and Solana's getTransaction replies. The proof is the one in
// crates/anchor/vectors.json (proofs.test.ts checks they agree), so it
// really verifies; only its landing carries a real-looking signature.
import { base58Encode, base64Encode, MEMO_PROGRAM, type Anchors, type Proof, type ProofView } from './proofs.ts'

export const ANCHOR_KEY = 'Anchor1111111111111111111111111111111111111'
export const SIGNATURE = base58Encode(Uint8Array.from({ length: 64 }, (_, i) => i + 1))
export const COMPUTE_BUDGET = 'ComputeBudget111111111111111111111111111111'
const SLOT = 389_120_455
const BLOCK_TIME = 1_765_300_000

/** The vectors' proof, before it landed. */
export const vectorProof: Proof = {
  anchor_key: ANCHOR_KEY,
  batch: 9,
  content: 'cmVjb3JkIDI=',
  count: 5,
  format: 'mb-proof/1',
  index: 2,
  kind: 'journal',
  leaf: 'c5fa8b085837539b2a2240796e3ee00515f693e01ce837c2370e08ca83629a96',
  memo: 'mb-anchor/1 4e68935a512b6533cf682985c745f3e45162e7237a012a498956f6eb4dd708e9 9 5',
  network: 'mainnet',
  path: [
    { hash: '8d6cca850f67b02dda90cfec051c3c085f9f123f0e2d42bc68c6c61d087ffda4', side: 'right' },
    { hash: 'c5059d27eadda825d4e7d0957e1d7a580c313cca19833012da02dceabbaac893', side: 'left' },
    { hash: 'c6b400d95c6be1c79756273fed10c74c1fb6699dee1a2ccf52a66b14f60cc464', side: 'right' },
  ],
  ref: '102',
  root: '4e68935a512b6533cf682985c745f3e45162e7237a012a498956f6eb4dd708e9',
}

export const proof: Proof = { ...vectorProof, landing: { signature: SIGNATURE, slot: SLOT, block_time: BLOCK_TIME } }

/** The same proof with the record's bytes changed ("record 3"): the leaf no longer matches. */
export const tampered: Proof = { ...proof, content: base64Encode(new TextEncoder().encode('record 3')) }

const explorer = `https://explorer.solana.com/tx/${SIGNATURE}`

export const views: Record<string, ProofView> = {
  'journal:102': { format: 'mb-proof-view/1', record: 'journal:102', state: 'landed', proof, current_matches: true, explorer, detail: 'In batch 9, on Solana since slot 389,120,455.' },
  'memo:12': {
    format: 'mb-proof-view/1',
    record: 'memo:12',
    state: 'pending',
    proof: { ...vectorProof, landing: null },
    current_matches: true,
    explorer: null,
    detail: 'In batch 9, which has been sent and not landed yet.',
  },
  'memo:13': { format: 'mb-proof-view/1', record: 'memo:13', state: 'not_batched', proof: null, current_matches: null, explorer: null, detail: 'It goes into the next batch.' },
  'memo:14': {
    format: 'mb-proof-view/1',
    record: 'memo:14',
    state: 'failed',
    proof: { ...vectorProof, landing: null },
    current_matches: true,
    explorer: null,
    detail: 'In batch 9, which was given up before it landed on Solana mainnet, so it is not on Solana.',
  },
}

/** The brain's answer for any record: a fixture, or not found. */
export function view(record: string): ProofView {
  return views[record] ?? { format: 'mb-proof-view/1', record, state: 'not_found', proof: null, current_matches: null, explorer: null, detail: '' }
}

const iso = (ms: number) => new Date(ms).toISOString()

export function anchors(now: number): Anchors {
  return {
    format: 'mb-anchors/1',
    network: 'mainnet',
    anchor_key: ANCHOR_KEY,
    anchor_key_pinned: true,
    state: { state: 'waiting', detail: 'Next batch in about 6 minutes.', last_batch: 11, last_landed_at: iso(now - 9 * 60_000), pending_leaves: 37, balance_lamports: 41_200_000, anchor_key: ANCHOR_KEY },
    pending_leaves: 37,
    batches: [
      {
        id: 11,
        root: 'b1d2c3e4f5a6978877665544332211ffeeddccbbaa99887766554433221100aa',
        count: 61,
        ranges: { journal: [5_573_330, 5_573_391], memo: [12, 12] },
        state: 'pending',
        signature: null,
        slot: null,
        block_time: null,
        created_at: iso(now - 60_000),
        explorer: null,
      },
      {
        id: 10,
        root: '0f1e2d3c4b5a69788796a5b4c3d2e1f00f1e2d3c4b5a69788796a5b4c3d2e1f0',
        count: 3,
        ranges: { policy: ['ab'.repeat(32), 'ab'.repeat(32)], proposal: [3, 4] },
        state: 'landed',
        signature: '3sig' + '1'.repeat(80),
        slot: SLOT + 1500,
        block_time: iso(now - 9 * 60_000),
        created_at: iso(now - 10 * 60_000),
        explorer: `https://explorer.solana.com/tx/3sig${'1'.repeat(80)}`,
      },
      {
        id: 9,
        root: vectorProof.root,
        count: 5,
        ranges: { journal: [100, 104] },
        state: 'landed',
        signature: SIGNATURE,
        slot: SLOT,
        block_time: BLOCK_TIME,
        created_at: iso(now - 20 * 60_000),
        explorer,
      },
    ],
  }
}

export const anchorsEmpty: Anchors = {
  format: 'mb-anchors/1',
  network: 'mainnet',
  anchor_key: null,
  state: { state: 'off', detail: 'Committing is off: the owner turns it on with MB_ANCHOR=1 once the anchor key is funded.', pending_leaves: 0, anchor_key: null },
  pending_leaves: 0,
  batches: [],
}

/** A getTransaction result as Solana returns it (encoding "json"): a v0
 * message with the compute limit and price, then one Memo instruction with
 * no accounts. With `version: 1`, as a version-1 transaction (SIMD-0385)
 * reads: the limit and price in the message's transactionConfig instead of
 * instructions, no lookup tables, so two accounts (the signer and the Memo
 * program), each with its balances. */
export function getTransaction(memo: string, opts: { signer?: string; err?: unknown; slot?: number; blockTime?: number; version?: 0 | 1 } = {}) {
  const tx = getTransactionV0(memo, opts)
  if (opts.version !== 1) return tx
  const { addressTableLookups: _l, ...message } = tx.transaction.message
  return {
    ...tx,
    meta: { ...tx.meta, preBalances: [50_000_000, 521_498_880], postBalances: [49_994_700, 521_498_880] },
    transaction: {
      ...tx.transaction,
      message: {
        ...message,
        accountKeys: [opts.signer ?? ANCHOR_KEY, MEMO_PROGRAM],
        header: { numReadonlySignedAccounts: 0, numReadonlyUnsignedAccounts: 1, numRequiredSignatures: 1 },
        instructions: [{ ...message.instructions[2], programIdIndex: 1 }],
        transactionConfig: { priorityFee: 300, computeUnitLimit: 30_000, loadedAccountsDataSizeLimit: 67_108_864, heapSize: null },
      },
    },
    version: 1,
  }
}

function getTransactionV0(memo: string, opts: { signer?: string; err?: unknown; slot?: number; blockTime?: number }) {
  const le = (v: number, n: number) => Array.from({ length: n }, (_, i) => Math.floor(v / 256 ** i) % 256)
  const limit = Uint8Array.from([2, ...le(30_000, 4)])
  const price = Uint8Array.from([3, ...le(10_000, 8)])
  const err = opts.err ?? null
  return {
    blockTime: opts.blockTime ?? BLOCK_TIME,
    meta: {
      computeUnitsConsumed: 17_405,
      err,
      fee: 5_300,
      innerInstructions: [],
      loadedAddresses: { readonly: [], writable: [] },
      logMessages: [`Program ${MEMO_PROGRAM} invoke [1]`, `Program log: Memo (len ${memo.length}): "${memo}"`, `Program ${MEMO_PROGRAM} success`],
      postBalances: [49_994_700, 1, 521_498_880],
      preBalances: [50_000_000, 1, 521_498_880],
      status: err == null ? { Ok: null } : { Err: err },
    },
    slot: opts.slot ?? SLOT,
    transaction: {
      message: {
        accountKeys: [opts.signer ?? ANCHOR_KEY, COMPUTE_BUDGET, MEMO_PROGRAM],
        addressTableLookups: [],
        header: { numReadonlySignedAccounts: 0, numReadonlyUnsignedAccounts: 2, numRequiredSignatures: 1 },
        instructions: [
          { accounts: [], data: base58Encode(limit), programIdIndex: 1, stackHeight: null },
          { accounts: [], data: base58Encode(price), programIdIndex: 1, stackHeight: null },
          { accounts: [], data: base58Encode(new TextEncoder().encode(memo)), programIdIndex: 2, stackHeight: null },
        ],
        recentBlockhash: base58Encode(new Uint8Array(32).fill(7)),
      },
      signatures: [SIGNATURE],
    },
    version: 0,
  }
}
