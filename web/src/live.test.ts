// node --test src/live.test.ts (Node strips the types itself).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import {
  agreementRows,
  brainRole,
  bps,
  explorer,
  feeAmount,
  entryWords,
  fitRows,
  formFrom,
  fromBase64,
  limitRows,
  ledgerSummary,
  limitsFromForm,
  ms,
  newestView,
  percentile,
  rate,
  reasonBars,
  sentWords,
  signedSol,
  solAmount,
  toLamports,
  tokenAmount,
  windowWords,
} from './live.ts'
import * as fx from './liveFixtures.ts'

test('amounts in SOL and token units', () => {
  assert.equal(solAmount(500_000_000), '0.5 SOL')
  assert.equal(solAmount(1_250_000_000_000), '1,250 SOL')
  assert.equal(tokenAmount(75_000_000, 6), '75')
  assert.equal(tokenAmount(1_500, 6), '0.0015')
  assert.equal(feeAmount(12_000), '0.000012 SOL')
  assert.equal(feeAmount(85_900), '0.0000859 SOL')
  assert.equal(toLamports('0.3'), 300_000_000)
  assert.equal(toLamports(' 1.5 '), 1_500_000_000)
  assert.equal(toLamports('0'), null)
  assert.equal(toLamports('abc'), null)
  assert.equal(toLamports('-1'), null)
})

test('windows and explorer links name the cluster', () => {
  assert.equal(windowWords(216_000), 'day')
  assert.equal(windowWords(108_000), '12 hours')
  assert.equal(explorer('address', 'X', 'devnet'), 'https://explorer.solana.com/address/X?cluster=devnet')
  assert.equal(explorer('tx', 'S', 'mainnet'), 'https://explorer.solana.com/tx/S')
})

test("the brain's limits as rows: SOL first, what's left now", () => {
  const r = brainRole(fx.mandateLive)
  assert.equal(r?.id, 3)
  const rows = limitRows(r)
  assert.deepEqual(
    rows.map((x) => [x.label, x.perWindow, x.left, x.window]),
    [
      ['SOL out', '0.5 SOL', '0.38 SOL', 'day'],
      ['Wrapped SOL out', '0.5 SOL', '0.38 SOL', 'day'],
      ['USDC out', '75 USDC', '75 USDC', 'day'],
      ['CAL out', '1,000 CAL', '400 CAL', 'day'],
    ],
  )
  assert.equal(rows[0].used, 120_000_000)
  assert.deepEqual(limitRows(null), [])
  assert.equal(brainRole(fx.mandateEmpty), null)
  assert.equal(brainRole(fx.mandateOff), null)
})

test('the limits form starts from the chain, else the defaults', () => {
  assert.deepEqual(formFrom(fx.mandateEmpty), { sol: '0.5', hours: '24', tokens: [{ mint: fx.USDC, symbol: 'USDC', amount: '75' }] })
  const f = formFrom(fx.mandateLive)
  assert.equal(f.sol, '0.5')
  assert.equal(f.hours, '24')
  assert.deepEqual(
    f.tokens.map((t) => [t.symbol, t.amount]),
    [
      ['USDC', '75'],
      ['CAL', '1000'],
    ],
  )
})

test('the form becomes a request, or says what is wrong', () => {
  const f = formFrom(fx.mandateLive)
  const ok = limitsFromForm(f, 6)
  assert.ok(ok.ok)
  if (ok.ok) {
    assert.equal(ok.limits.sol_per_window, 0.5)
    assert.equal(ok.limits.window_hours, 24)
    assert.deepEqual(ok.limits.tokens[1], { mint: fx.CAL, amount: 1000, symbol: 'CAL' })
  }
  // Blank rows are ignored.
  const blank = limitsFromForm({ ...f, tokens: [...f.tokens, { mint: '', symbol: '', amount: '' }] }, 6)
  assert.ok(blank.ok && blank.limits.tokens.length === 2)
  const err = (g: typeof f, max = 6) => {
    const r = limitsFromForm(g, max)
    return r.ok ? '' : r.error
  }
  assert.match(err({ ...f, sol: '0' }), /SOL per window/)
  assert.match(err({ ...f, hours: '0.5' }), /1 to 720 hours/)
  assert.match(err({ ...f, tokens: [{ mint: 'nope', symbol: '', amount: '1' }] }), /not a token mint/)
  assert.match(err({ ...f, tokens: [f.tokens[0], f.tokens[0]] }), /listed twice/)
  assert.match(err({ ...f, tokens: [{ mint: 'So11111111111111111111111111111111111111112', symbol: '', amount: '1' }] }), /follows the SOL limit/)
  assert.match(err({ ...f, tokens: [{ ...f.tokens[0], amount: '-3' }] }), /must be positive/)
  assert.match(err(f, 1), /At most 1 tokens/)
})

test("sent's status in plain words", () => {
  assert.deepEqual(sentWords({ status: 'landed', signer_reloaded: true, note: null }), { health: 'good', text: 'Done. The signer has the new mandate.' })
  assert.equal(sentWords({ status: 'landed', signer_reloaded: false, note: 'no signer is running (start mb-signer)' }).health, 'warning')
  assert.equal(sentWords({ status: 'failed', signer_reloaded: false, note: null }).health, 'critical')
  assert.equal(sentWords({ status: 'unknown', signer_reloaded: false, note: null }).text, 'Not confirmed yet.')
})

test('the agreement report: p50 and p90 per measure, reasons largest first', () => {
  const rows = agreementRows(fx.shadow)
  assert.deepEqual(rows[0], { label: 'Out amount, chain vs paper', n: 4, p50: '-50 bps', p90: '+100 bps' })
  assert.deepEqual(rows[1], { label: 'Out amount, size of the gap', n: 4, p50: '50 bps', p90: '200 bps' })
  assert.equal(rows[3].p50, '98,000')
  assert.equal(rows[4].p90, '6')
  assert.equal(agreementRows(fx.shadowEmpty)[0].p50, '–')
  assert.deepEqual(reasonBars(fx.shadow.failures), [
    { reason: 'ExceededSlippage', count: 2, share: 1 },
    { reason: 'custom:6023', count: 1, share: 0.5 },
  ])
  assert.deepEqual(reasonBars({ a: 0 }), [])
  assert.equal(rate(4 / 7), '57.1%')
  assert.equal(rate(null), '–')
  assert.equal(bps(0), '0 bps')
})

test('the calibration ledger: summary, legs and the fit', () => {
  const s = ledgerSummary(fx.calibration)
  assert.equal(s.pairs, 5)
  assert.deepEqual([s.attempted, s.filled, s.notLanded], [4, 3, 1])
  // Filled live landings: 540, 620, 1480 ms → p50 620, p90 1480.
  assert.equal(s.landingP50, 620_000)
  assert.equal(s.landingP90, 1_480_000)
  assert.equal(s.networkLamports, 12_000 + 11_500 + 31_000 + 5_000)
  assert.equal(s.shortfallMean, -76_666.7)
  assert.equal(ms(620_000), '620 ms')
  assert.equal(ms(null), '–')
  assert.equal(signedSol(-50_000), '-0.00005 SOL')
  assert.equal(signedSol(20_000), '+0.00002 SOL')
  assert.equal(signedSol(0), '0 SOL')
  const p = fx.calibration.pairs
  assert.equal(p[0].shortfall_lamports, -50_000)
  assert.equal(entryWords(p[0].live), 'Filled')
  assert.equal(entryWords(p[3].live), 'Not landed')
  assert.equal(entryWords({ ...p[3].live, failure: 'slippage' }), 'Failed (slippage)')
  assert.equal(entryWords(p[4].live), 'Pending')
  const f = fitRows(fx.calibration)
  assert.deepEqual(f[1], { label: 'Landing delay p50', value: '1,200 ms', from: 'default' })
  assert.deepEqual(f[4], { label: 'Never lands', value: '15%', from: 'default' })
  assert.equal(percentile([], 0.5), null)
  assert.equal(percentile([3, 1, 2], 0.5), 2)
})

test('base64 to bytes', () => {
  assert.deepEqual([...fromBase64('AQID')], [1, 2, 3])
})

test('the mandate view: an action’s answer until a newer poll', () => {
  const at = (view: string, t: number) => ({ view, at: t })
  // Nothing yet, or only the poll.
  assert.equal(newestView(null, null), null)
  assert.equal(newestView(at('p', 1), null), 'p')
  // The action's answer arrived at 5: it beats the poll asked at 1, and a
  // poll asked before it arrived (answered later, maybe from older state).
  assert.equal(newestView(null, at('fresh', 5)), 'fresh')
  assert.equal(newestView(at('old', 1), at('fresh', 5)), 'fresh')
  assert.equal(newestView(at('in flight', 5), at('fresh', 5)), 'fresh')
  // A poll asked after it arrived wins again: the panel keeps refreshing.
  assert.equal(newestView(at('newer', 15), at('fresh', 5)), 'newer')
})
