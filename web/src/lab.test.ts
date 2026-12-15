// node --test src/lab.test.ts (Node strips the types itself).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import type { Promotion, Scenario, Standings } from './api.ts'
import {
  both,
  compareRows,
  costRows,
  curve,
  duration,
  entrantHref,
  entrantName,
  money,
  passed,
  provenanceRows,
  scenarioLines,
  sharpeTrack,
  solSize,
  stageSteps,
  standingsOf,
  usDate,
  venueRows,
  verdictOf,
} from './lab.ts'
import { demotedEntrant, entrant, GBDT, gbdtDetail, oldDetail, promotion, report, reportUsdc, searchEntrant, STRESS_LINES, tournament, tournamentBare, venues } from './labFixtures.ts'

test('money keeps the currency and the sign', () => {
  assert.equal(money(0.0466, 'SOL', true), '+0.0466 SOL')
  assert.equal(money(-0.0215, 'SOL'), '−0.0215 SOL')
  assert.equal(money(196.38, 'USDC', true), '+$196.38')
  assert.equal(money(-4.89, 'usdc', true), '−$4.89')
  assert.equal(money(0.0042, 'USDC'), '$0.0042', 'sub-cent amounts keep their digits')
  assert.equal(money(null, 'SOL'), '–')
  assert.equal(money(Number.NaN, 'SOL'), '–')
  assert.deepEqual(both({ sol: 0.1874, usdc: 42.59 }, 'USDC'), ['+$42.59', '+0.1874 SOL'])
  assert.equal(both(undefined), null)
})

test('durations from microseconds', () => {
  assert.equal(duration(300_000_000), '5 min')
  assert.equal(duration(2_500_000), '2.5 s')
  assert.equal(duration(400_000), '400 ms')
  assert.equal(duration(3 * 86_400e6), '3 days')
})

test('stage road: a model in trial', () => {
  const { steps, retired } = stageSteps('trial', gbdtDetail.history)
  assert.deepEqual(
    steps.map((s) => [s.stage, s.state, s.change?.author ?? null]),
    [
      ['candidate', 'done', 'agent:lab-1'],
      ['trial', 'current', 'agent:lab-1'],
      ['promoted', 'ahead', null],
    ],
  )
  assert.equal(retired, null)
})

test('stage road: retired from trial keeps where it got to', () => {
  // History out of order on purpose: the road sorts it by time.
  const { steps, retired } = stageSteps('retired', [...oldDetail.history].reverse())
  assert.deepEqual(
    steps.map((s) => s.state),
    ['done', 'done', 'skipped'],
  )
  assert.equal(retired?.author, 'owner')
  assert.equal(retired?.from_stage, 'trial')
})

test('provenance rows: folds, embargo, θ, held-out start, dataset, template, libraries', () => {
  const rows = Object.fromEntries(provenanceRows(gbdtDetail.provenance).map((r) => [r.label, r.value]))
  assert.equal(rows['Folds'], '4 walk-forward')
  assert.equal(rows['Embargo'], '5 min before each validation window')
  assert.equal(rows['θ'], '0.41 (chosen on validation)')
  assert.equal(rows['Held out from'], 'Dec 6, 2025, 08:26 UTC')
  assert.equal(rows['Rows'], '3,600, 2,790 fitted')
  assert.equal(rows['Dataset'], 'mb-labels/1 · c95ab380db7b')
  assert.equal(rows['Template'], 'momentum · 0d1405caa8f7')
  assert.match(rows['Libraries'], /^lightgbm 4\.7\.0 · mb-trainer 0\.1\.0/)
  // Absent fields are left out, not shown as blanks.
  assert.equal(provenanceRows({}).length, 0)
  assert.ok(!('Commit' in rows))
})

test('standings: live before the hourly pass, judged after it', () => {
  const bare = standingsOf(tournamentBare.entrants[0])!
  assert.equal(bare.trades, 23)
  assert.equal(passed(bare), false)
  assert.equal(verdictOf(bare), null)
  const s = standingsOf(entrant)!
  assert.equal(s.stressed_p90?.delay_s, 2)
  assert.equal(s.eligible, false)
  assert.equal(typeof s.eligibility, 'string')
  assert.equal(passed(s), true)
  assert.equal(standingsOf({ ...entrant, standings: null as unknown as Standings }), null)
})

test('the promotion verdict is an object: its label and reason, never a string method on it', () => {
  // F1: `promotion` is the rule's serialized `Promotion`.
  assert.equal(typeof entrant.standings.promotion, 'object')
  assert.deepEqual(verdictOf(entrant.standings), { label: 'Too few trades', reason: '23 closed trades; judged from 30', health: 'warning' })
  assert.equal(verdictOf(searchEntrant.standings)?.label, 'Passes')
  // Right after a demotion the entrant's `promotion` is the demotion verdict.
  assert.deepEqual(verdictOf(demotedEntrant.standings), { label: 'Demoted', reason: 'stressed mean per trade since promotion is below zero', health: 'serious' })
  // A promoted model's verdict is in `demotion`.
  assert.equal(verdictOf({ ...entrant.standings, promotion: null, demotion: { demoted: false, reason: 'above its bar' } })?.label, 'Kept')
  // Null, absent or unrecognised: nothing, without throwing.
  assert.equal(verdictOf({ ...entrant.standings, promotion: null }), null)
  assert.equal(verdictOf(undefined), null)
  assert.equal(verdictOf({ ...entrant.standings, promotion: 'in trial' as unknown as Promotion }), null)
  assert.equal(verdictOf({ ...entrant.standings, promotion: {} as Promotion }), null)
  assert.equal(verdictOf({ ...entrant.standings, promotion: { ...promotion, verdict: 'new_rule' as Promotion['verdict'] } })?.label, 'new rule')
})

test('entrants are keyed by subject; only models link to a detail page', () => {
  // F13: a rule-search entrant has no hash.
  const subjects = tournament.entrants.map((e) => e.subject)
  assert.equal(new Set(subjects).size, subjects.length)
  assert.equal(searchEntrant.hash, null)
  assert.equal(entrantHref(searchEntrant), null)
  assert.equal(entrantName(searchEntrant), 'momentum-search-c7')
  assert.equal(entrantHref(entrant), `#/lab/${GBDT}`)
  assert.equal(entrantName(entrant), 'gbdt-net-positive')
})

test('report window in µs, the scenario as lines, capacity sizes in SOL', () => {
  // F2: mb-report/1's window is microseconds and the scenario an object.
  assert.equal(usDate(report.window.from).toISOString(), '2026-11-30T00:00:00.000Z')
  assert.equal(usDate(report.window.to).toISOString(), '2026-12-06T00:00:00.000Z')
  assert.equal(typeof report.stressed.scenario, 'object')
  assert.deepEqual(scenarioLines(report.stressed.scenario), STRESS_LINES)
  assert.deepEqual(scenarioLines(undefined), [])
  assert.deepEqual(scenarioLines({ description: 'x' } as unknown as Scenario), [])
  // Sizes are SOL whatever the accounting currency.
  assert.equal(reportUsdc.currency, 'USDC')
  assert.deepEqual(curve(reportUsdc.capacity.points).x.map(solSize), ['0.025 SOL', '0.05 SOL', '0.1 SOL', '0.2 SOL', '0.4 SOL'])
})

test('curves come out in x order without bad points', () => {
  const pts = [...report.decay.points].reverse()
  pts.push({ x: Number.NaN, trades: 0, net_pnl: 0, edge: 0, retained: null })
  const c = curve(pts)
  assert.deepEqual(c.x, [0.4, 1, 2, 5, 10])
  assert.deepEqual(c.y, [0.006086, 0.0048, 0.0028, -0.0005, -0.003])
  assert.equal(c.trades[0], 142)
})

test('base beside stressed, with every cost and both currencies', () => {
  const rows = Object.fromEntries(compareRows(report).map((r) => [r.label, [r.base, r.stressed]]))
  assert.deepEqual(rows['Trades'], ['142', '131'])
  assert.deepEqual(rows['Won'], ['50%', '44%'])
  assert.deepEqual(rows['Net P&L, SOL'], ['+0.8642 SOL', '+0.1874 SOL'])
  assert.deepEqual(rows['Net P&L, USDC'], ['+$196.38', '+$42.59'])
  assert.deepEqual(rows['Pool fees'], ['0.7100 SOL', '0.9825 SOL'])
  assert.deepEqual(rows['Network costs'], ['0.0284 SOL', '0.0393 SOL'])
  assert.deepEqual(rows['Hop legs'], ['not modelled', 'not modelled'])
  assert.deepEqual(rows['Break-even cost per round trip'], ['+0.0061 SOL', '+0.0014 SOL'])
})

test('cost rows mark hop legs not modelled', () => {
  const c = costRows({ pool_fees: 1.5, network: 0.2, hop_legs: 0.9, hop_modelled: false }, 'USDC')
  assert.deepEqual(
    c.map((r) => r.value),
    ['$1.50', '$0.20', '$0.90 · not modelled'],
  )
  assert.equal(costRows(report.base.costs, 'SOL')[2].value, 'none · not modelled')
})

test('the deflated-Sharpe track puts the estimate and the bar on one scale', () => {
  const t = sharpeTrack(report.variants.deflated)
  assert.ok(t.bar > t.sharpe, 'this variant is below the bar')
  assert.ok(Math.abs(t.bar - 0.8) < 1e-12, 'the bar sits at 1/1.25 of the track')
  assert.ok(Math.abs(t.sharpe - 0.1477 / (0.1873 * 1.25)) < 1e-12)
  assert.deepEqual(sharpeTrack({ ...report.variants.deflated, sharpe: -1, bar: 0 }), { sharpe: 0, bar: 0, max: 1 })
})

test('venues by qualifying volume with their share', () => {
  const rows = venueRows({ ...venues, venues: [...venues.venues].reverse() })
  assert.deepEqual(
    rows.map((r) => r.dex),
    ['raydium', 'pumpswap', 'meteora-damm-v2', 'orca'],
  )
  const total = 18_400_000 + 9_820_000 + 2_310_000 + 410_000
  assert.equal(rows[0].share, 18_400_000 / total)
  assert.equal(venueRows({ ...venues, venues: [] }).length, 0)
})
