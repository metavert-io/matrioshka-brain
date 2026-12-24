// Ask the Brain's charts (ask/ask.ts chartsOf, ask/chartFormat.ts): every
// chart type the contract names is read, each limit holds, anything malformed
// is left out, a turn's old single `chart` still draws, numbers read in their
// unit, axes get clean ticks, and each chart sits after the paragraph its
// `at` names.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { answerOf, chartOf, chartsOf, sourcesOf, type BarChart, type Chart, type DonutChart, type LineChart, type ScatterChart } from './ask/ask.ts'
import { chartSlots, chartSummary, donutSlices, fitRange, formatValue, heatStep, isDiverging, logTicks, niceTicks, numbersTable, spansOf, stepDecimals, tickFormat, unusualPoints } from './ask/chartFormat.ts'
import { parseAnswer } from './ask/format.ts'
import * as fx from './ask/askFixtures.ts'

const NOW = Date.UTC(2026, 11, 19, 12, 0, 0)
const rows = (n: number, f: (i: number) => Record<string, unknown>) => Array.from({ length: n }, (_, i) => f(i))
const bar = (n: number, extra: Record<string, unknown> = {}) => ({ type: 'bar', title: 'Bars', xKey: 'x', series: [{ key: 'v', label: 'Value' }], data: rows(n, (i) => ({ x: `c${i}`, v: i + 1 })), ...extra })
const candle = (i: number) => ({ t: NOW + i * 900_000, open: 10, high: 12, low: 9, close: 11 })

test('every chart type in the fixtures is read, and reading one again changes nothing', () => {
  const answers = [fx.solCandles(1), fx.coinCandles(2), fx.priceLine(3), fx.movers(4), fx.pools(5), fx.graduationHours(6), fx.twoCharts(7), fx.answer(8)]
  const charts = answers.flatMap((a) => answerOf(a as unknown as Record<string, unknown>).charts)
  assert.deepEqual([...new Set(charts.map((c) => c.type))].sort(), ['area', 'bar', 'candle', 'donut', 'heatmap', 'line', 'scatter'])
  assert.equal(charts.length, 10)
  // A turn kept by the panel is read again before it's drawn: the same chart comes back.
  assert.deepEqual(chartsOf(charts), charts.slice(0, 2))
  for (const c of charts) assert.deepEqual(chartOf(c), c)
})

test('each type keeps the fields it was given', () => {
  const [candles] = answerOf(fx.coinCandles(1) as unknown as Record<string, unknown>).charts
  assert.equal(candles.type, 'candle')
  if (candles.type === 'candle') {
    assert.equal(candles.interval, '1h')
    assert.equal(candles.data.length, 24)
    assert.ok(candles.data.every((k) => k.volume != null && k.high >= Math.max(k.open, k.close) && k.low <= Math.min(k.open, k.close)))
  }
  const [sol] = answerOf(fx.solCandles(1) as unknown as Record<string, unknown>).charts
  assert.ok(sol.type === 'candle' && sol.data.every((k) => k.volume === null))
  const [line] = answerOf(fx.priceLine(1) as unknown as Record<string, unknown>).charts as LineChart[]
  assert.equal(line.time, true)
  assert.equal(line.volumeKey, 'volume')
  assert.equal(line.unit, 'usd')
  const [donut, scatter] = answerOf(fx.pools(1) as unknown as Record<string, unknown>).charts
  assert.equal(donut.type, 'donut')
  assert.ok(scatter.type === 'scatter' && scatter.nameKey === 'symbol' && scatter.xLabel === 'SOL in the pool after 6 hours' && scatter.at === null)
})

test('the limits: rows, series, slices, points, cells, candles and two charts at most', () => {
  assert.equal(chartOf(bar(1)), null)
  assert.equal(chartOf(bar(2))?.data.length, 2)
  assert.equal(chartOf(bar(24))?.data.length, 24)
  assert.equal(chartOf(bar(25)), null)
  // Series: 1 to 4, each its own field.
  assert.equal(chartOf(bar(3, { series: [] })), null)
  const four = [1, 2, 3, 4].map((k) => ({ key: `s${k}` }))
  assert.equal((chartOf({ ...bar(3), series: four, data: rows(3, (i) => ({ x: `c${i}`, s1: 1, s2: 2, s3: 3, s4: 4 })) }) as BarChart).series.length, 4)
  assert.equal(chartOf({ ...bar(3), series: [...four, { key: 's5' }] }), null)
  assert.equal(chartOf({ ...bar(3), series: [{ key: 'v' }, { key: 'v' }] }), null)
  assert.equal(chartOf({ ...bar(3), series: [{ key: 'x' }] }), null)
  // Lines and areas: 2 to 120 rows.
  const line = (n: number) => ({ type: 'line', title: 'L', xKey: 't', time: true, series: [{ key: 'p' }], data: rows(n, (i) => ({ t: NOW + i * 60_000, p: i })) })
  assert.equal(chartOf(line(120))?.data.length, 120)
  assert.equal(chartOf(line(121)), null)
  assert.equal(chartOf({ ...line(2), type: 'area' })?.type, 'area')
  // Donuts: 2 to 12 slices, none below zero.
  const donut = (n: number, v = (i: number) => i + 1) => ({ type: 'donut', nameKey: 'n', valueKey: 'v', data: rows(n, (i) => ({ n: `s${i}`, v: v(i) })) })
  assert.equal(chartOf(donut(1)), null)
  assert.equal(chartOf(donut(12))?.data.length, 12)
  assert.equal(chartOf(donut(13)), null)
  assert.equal(chartOf(donut(4, (i) => (i === 2 ? -1 : 3))), null, 'a slice below zero leaves the whole donut out')
  assert.equal(chartOf(donut(3, () => 0)), null, 'a donut of nothing')
  // Scatters: 3 to 60 points.
  const scatter = (n: number) => ({ type: 'scatter', xKey: 'a', yKey: 'b', data: rows(n, (i) => ({ a: i, b: i * 2 })) })
  assert.equal(chartOf(scatter(2)), null)
  assert.equal(chartOf(scatter(3))?.data.length, 3)
  assert.equal(chartOf(scatter(60))?.data.length, 60)
  assert.equal(chartOf(scatter(61)), null)
  // Heatmaps: at most 24 columns by 12 rows.
  const heat = (xs: number, ys: number) => ({ type: 'heatmap', xKey: 'x', yKey: 'y', valueKey: 'v', data: rows(xs * ys, (i) => ({ x: `x${i % xs}`, y: `y${Math.floor(i / xs)}`, v: i })) })
  assert.equal(chartOf(heat(24, 12))?.data.length, 288)
  assert.equal(chartOf(heat(25, 2)), null)
  assert.equal(chartOf(heat(2, 13)), null)
  // Candles: 2 to 120.
  const candles = (n: number) => ({ type: 'candle', interval: '15m', data: rows(n, candle) })
  assert.equal(chartOf(candles(1)), null)
  assert.equal(chartOf(candles(120))?.data.length, 120)
  assert.equal(chartOf(candles(121)), null)
  // At most two charts an answer; a title at most 80 characters.
  assert.equal(chartsOf([bar(2), bar(3), bar(4)]).length, 2)
  assert.equal(chartOf(bar(2, { title: 'x'.repeat(200) }))!.title.length, 80)
})

test('anything malformed is left out', () => {
  for (const v of [null, 3, 'bar', [], { type: 'pie', data: [] }, { type: 'bar', data: 'x' }, { type: 'bar', xKey: 'x', series: [{ key: 'v' }] }, bar(3, { xKey: '' }), bar(3, { series: [{ label: 'no key' }] })])
    assert.equal(chartOf(v), null, JSON.stringify(v))
  assert.deepEqual(chartsOf('nope'), [])
  assert.deepEqual(chartsOf([null, { type: 'heatmap' }, bar(2)]).length, 1)
  // A row that doesn't read is left out (the chart stays when enough are left).
  const b = chartOf({ ...bar(3), data: [{ x: 'a', v: 1 }, { x: 'b', v: 'two' }, { v: 3 }, { x: 'd', v: Infinity }, { x: 'e', v: 5 }] }) as BarChart
  assert.deepEqual(
    b.data.map((r) => r.x),
    ['a', 'e'],
  )
  // A time axis needs epoch ms: a row whose x isn't a number goes; rows are put in time order, one per moment.
  const l = chartOf({ type: 'line', xKey: 't', time: true, series: [{ key: 'p' }], data: [{ t: 3000, p: 3 }, { t: 'noon', p: 1 }, { t: 1000, p: 1 }, { t: 1000, p: 9 }, { t: 2000, p: null }, { t: 4000, p: 4 }] }) as LineChart
  assert.deepEqual(
    l.data.map((r) => r.t),
    [1000, 3000, 4000],
  )
  // A volume pane only on a time axis, and only with volume in it.
  assert.equal((chartOf({ type: 'line', xKey: 'x', series: [{ key: 'p' }], volumeKey: 'v', data: rows(3, (i) => ({ x: `d${i}`, p: i, v: 9 })) }) as LineChart).volumeKey, null)
  assert.equal((chartOf({ type: 'line', xKey: 't', time: true, series: [{ key: 'p' }], volumeKey: 'v', data: rows(3, (i) => ({ t: i, p: i, v: 'lots' })) }) as LineChart).volumeKey, null)
  // A candle whose high and low don't bound it is left out.
  const k = chartOf({ type: 'candle', data: [candle(0), { ...candle(1), high: 10.5 }, candle(2), { ...candle(3), low: 'x' }] })
  assert.equal(k?.data.length, 2)
  // Unknown units, intervals and places are dropped, not guessed; `at` is a whole paragraph count.
  const c = chartOf({ ...bar(2), unit: 'eur', at: -1 })!
  assert.equal(c.unit, null)
  assert.equal(c.at, null)
  assert.equal(chartOf({ ...bar(2), at: 1.7 })!.at, 1)
  assert.equal((chartOf({ type: 'candle', interval: '3m', data: rows(2, candle) }) as Extract<Chart, { type: 'candle' }>).interval, null)
  // Labels are one line of text.
  assert.equal(chartOf(bar(2, { title: 'Two\nlines   here' }))!.title, 'Two lines here')
})

test('a turn stored with one old-style chart still draws it, as a list of one', () => {
  const old = { type: 'bar', title: 'SOL in the pool after an hour', data: [{ label: '$DUCKCLUB', value: 190 }, { label: '$OTTER', value: 80 }] }
  for (const d of [{ chart: old }, { charts: [old] }]) {
    const [c] = answerOf(d).charts as BarChart[]
    assert.equal(c.type, 'bar')
    assert.equal(c.xKey, 'label')
    assert.deepEqual(c.series, [{ key: 'value', label: 'SOL in the pool after an hour' }])
    assert.deepEqual(c.data, [
      { label: '$DUCKCLUB', value: 190 },
      { label: '$OTTER', value: 80 },
    ])
    assert.equal(c.at, null, 'after the text, where it always was')
  }
  const line = answerOf({ chart: { type: 'line', title: '', data: [{ label: 'a', value: 1 }, { label: 'b', value: 2 }] } }).charts[0] as LineChart
  assert.equal(line.time, false)
  assert.equal(line.series[0].label, 'value')
  assert.match(chartSummary(answerOf(fx.answer(1) as unknown as Record<string, unknown>).charts[0]), /\$DUCKCLUB 190, \$OTTER 80, \$FROG 31/)
})

test('numbers in their unit', () => {
  const usd = (v: number) => formatValue(v, 'usd')
  assert.equal(usd(0.0000123), '$0.0000123')
  assert.equal(usd(0.00004123), '$0.0000412')
  assert.equal(usd(0.123456), '$0.123')
  assert.equal(usd(0), '$0')
  assert.equal(usd(1.5), '$1.50')
  assert.equal(usd(190), '$190')
  assert.equal(usd(187.42), '$187.42')
  assert.equal(usd(1234), '$1.23k')
  assert.equal(usd(12_345), '$12.3k')
  assert.equal(usd(450_000), '$450k')
  assert.equal(usd(999_950), '$1M')
  assert.equal(usd(1_200_000), '$1.2M')
  assert.equal(usd(-5400), '-$5.4k')
  assert.equal(formatValue(12.3, 'usd', { signed: true }), '+$12.30')
  assert.equal(formatValue(12.34, 'sol'), '12.3 SOL')
  assert.equal(formatValue(84.237, 'sol'), '84.2 SOL')
  assert.equal(formatValue(1.234, 'sol'), '1.23 SOL')
  assert.equal(formatValue(0.5, 'sol'), '0.5 SOL')
  assert.equal(formatValue(45_000, 'sol'), '45k SOL')
  assert.equal(formatValue(12.54, 'pct'), '12.5%')
  assert.equal(formatValue(350.4, 'pct'), '350%')
  assert.equal(formatValue(0.052, 'pct'), '0.052%')
  assert.equal(formatValue(12.5, 'pct', { signed: true }), '+12.5%')
  assert.equal(formatValue(-8.06, 'pct', { signed: true }), '-8.1%')
  assert.equal(formatValue(0, 'pct', { signed: true }), '0%')
  assert.equal(formatValue(1520, 'count'), '1,520')
  assert.equal(formatValue(2_500_000, 'count'), '2.5M')
  // No unit (a chart stored before units): as the panel always showed it.
  assert.equal(formatValue(190, null), '190')
  assert.equal(formatValue(1234.5, null), '1,235')
  assert.equal(formatValue(12.345, null), '12.35')
  assert.equal(formatValue(NaN, 'usd'), '–')
})

test('axes get clean ticks, labelled in the unit', () => {
  const t = niceTicks(0, 190, 4, true)
  assert.deepEqual(t.ticks, [0, 50, 100, 150, 200])
  assert.deepEqual(niceTicks(182.3, 190.8, 4).ticks, [182, 184, 186, 188, 190, 192])
  assert.deepEqual(niceTicks(-86.1, 124.6, 4, true).ticks, [-100, -50, 0, 50, 100, 150])
  // One value: still an axis around it.
  assert.ok(niceTicks(5, 5).ticks.length >= 2)
  assert.equal(stepDecimals(2.5), 1)
  assert.equal(stepDecimals(0.000005), 6)
  assert.equal(stepDecimals(0.00001), 5)
  assert.equal(stepDecimals(20), 0)
  const p = niceTicks(182.3, 190.8, 4)
  assert.deepEqual(p.ticks.map(tickFormat('usd', p)), ['$182', '$184', '$186', '$188', '$190', '$192'])
  const half = niceTicks(1, 2.6, 4)
  assert.deepEqual(half.ticks.map(tickFormat('sol', half)), ['1.0 SOL', '1.5 SOL', '2.0 SOL', '2.5 SOL', '3.0 SOL'])
  const tiny = niceTicks(0.0000412, 0.0000655, 3)
  assert.deepEqual(tiny.ticks.map(tickFormat('usd', tiny)), ['$0.00004', '$0.00005', '$0.00006', '$0.00007'])
  const big = niceTicks(0, 38_000, 4, true)
  assert.deepEqual(big.ticks.map(tickFormat('usd', big)), ['$0', '$10k', '$20k', '$30k', '$40k'])
  const pct = niceTicks(-86.1, 124.6, 4, true)
  assert.equal(tickFormat('pct', pct)(-50), '-50%')
  assert.equal(tickFormat('sol', niceTicks(0, 340, 4, true))(100), '100 SOL')
})

test('each chart sits after the paragraph its `at` names', () => {
  assert.deepEqual(chartSlots(3, [{ at: 0 }, { at: 1 }]), [[0], [1], [], []])
  assert.deepEqual(chartSlots(2, [{ at: null }, { at: 9 }]), [[], [], [0, 1]], 'none, or past the end: after the text')
  assert.deepEqual(chartSlots(0, [{ at: 2 }]), [[0]], 'no text: the chart alone')
  assert.deepEqual(chartSlots(2, [{ at: 1 }, { at: 1 }]), [[], [0, 1], []], 'two in one place keep their order')
  // The fixture's text: a paragraph, a list, two paragraphs; the bar after the list, the area after the third block.
  const a = answerOf(fx.twoCharts(1) as unknown as Record<string, unknown>)
  const blocks = parseAnswer(a.text, { cites: ['e1', 'e2'] })
  assert.deepEqual(
    blocks.map((b) => b.t),
    ['p', 'ul', 'p', 'p'],
  )
  assert.deepEqual(chartSlots(blocks.length, a.charts), [[], [], [0], [1], []])
})

test('a donut past six slices folds its smallest into "Other"; shares add up', () => {
  const d = answerOf(fx.pools(1) as unknown as Record<string, unknown>).charts[0] as DonutChart
  const s = donutSlices(d)
  assert.deepEqual(
    s.map((x) => x.name),
    ['$DUCKCLUB', '$OTTER', '$HERON', '$MOLE', '$BADGER', 'Other (3)'],
  )
  assert.equal(s[5].color, 'var(--c-other)')
  assert.equal(Math.round(s[5].value * 10) / 10, 25.3)
  assert.ok(Math.abs(s.reduce((a, x) => a + x.share, 0) - 1) < 1e-9)
  // The table and the summary still name every slice.
  assert.equal(numbersTable(d).rows.length, 8)
  assert.match(chartSummary(d), /\$FROG 4\.1 SOL/)
  assert.equal(donutSlices(d, Infinity).length, 8)
})

test('an answer credits who its data came from, with the sources of its charts', () => {
  const [c] = chartsOf([{ type: 'candle', title: 't', at: 0, interval: '1h', sources: ['solana'], data: [
    { t: 1, open: 1, high: 2, low: 1, close: 2 }, { t: 2, open: 2, high: 3, low: 2, close: 3 },
  ] }])
  assert.deepEqual(sourcesOf(['jupiter', 'nope', 'coingecko'], [c]), ['coingecko', 'solana', 'jupiter'])
  assert.deepEqual(sourcesOf(undefined), [])
  assert.deepEqual(answerOf({ text: 'x', sources: ['coingecko'] }).sources, ['coingecko'])
  // The substance lookup's reads of GitHub are credited, last.
  assert.deepEqual(sourcesOf(['github', 'solana']), ['solana', 'github'])
})

test('a scatter whose point label is named like an axis keeps its numbers', () => {
  const [c] = chartsOf([
    { type: 'scatter', title: 't', at: 0, xKey: 'x', yKey: 'y', nameKey: 'x', data: [{ x: 1, y: 2 }, { x: 3, y: 4 }, { x: 5, y: 6 }] },
  ]) as ScatterChart[]
  assert.ok(c, 'still drawn')
  assert.equal(c.nameKey, null)
  assert.deepEqual(c.data[0], { x: 1, y: 2 })
})

test('a six-slice donut never reaches for a sixth series colour', () => {
  const d = {
    type: 'donut',
    title: 'Six',
    at: 0,
    nameKey: 'k',
    valueKey: 'v',
    data: [6, 5, 4, 3, 2, 1].map((v, i) => ({ k: `S${i + 1}`, v })),
  } as unknown as DonutChart
  const s = donutSlices(d)
  assert.deepEqual(
    s.map((x) => x.name),
    ['S1', 'S2', 'S3', 'S4', 'S5', 'S6'],
  )
  assert.ok(s.every((x) => /^var\(--c-(s[1-5]|other)\)$/.test(x.color)), JSON.stringify(s.map((x) => x.color)))
  assert.equal(s[5].color, 'var(--c-other)')
  assert.equal(s[5].folded, 0)
})

test('diverging bars, heatmap steps and the numbers table', () => {
  const m = answerOf(fx.movers(1) as unknown as Record<string, unknown>).charts[0] as BarChart
  assert.equal(isDiverging(m), true)
  assert.equal(isDiverging(chartOf(bar(3)) as BarChart), false)
  assert.equal(heatStep(0, 0, 10), 0)
  assert.equal(heatStep(10, 0, 10), 4)
  assert.equal(heatStep(5, 0, 10), 2)
  assert.equal(heatStep(3, 3, 3), 2, 'one value: the middle step')
  const sol = answerOf(fx.solCandles(1) as unknown as Record<string, unknown>).charts[0]
  assert.deepEqual(numbersTable(sol).head, ['Time', 'Open', 'High', 'Low', 'Close'])
  const coin = answerOf(fx.coinCandles(1) as unknown as Record<string, unknown>).charts[0]
  assert.deepEqual(numbersTable(coin).head, ['Time', 'Open', 'High', 'Low', 'Close', 'Volume'])
  assert.match(numbersTable(coin).rows[0][1], /^\$\d+(\.\d+)?k$/)
  const line = answerOf(fx.priceLine(1) as unknown as Record<string, unknown>).charts[0]
  assert.deepEqual(numbersTable(line).head, ['Time', 'Price', 'Volume'])
  assert.match(numbersTable(line).rows[0][1], /^\$0\.0000\d+$/)
  assert.match(chartSummary(sol, 'UTC'), /^SOL in USD, 15-minute candles: 20 15-minute candles from .+; opened at \$\d+\.\d{2}, closed at/)
})

test('one wild candle is found, the rest set the fitted scale, and a log scale spans all of it', () => {
  const spans = Array.from({ length: 20 }, (_, i) => ({ high: 100_000 + i * 2_000, low: 95_000 + i * 2_000 }))
  spans[12] = { high: 695_000_000, low: 120_000 }
  spans[13] = { high: 130_000, low: 0 }
  assert.deepEqual(unusualPoints(spans), [12, 13])
  assert.deepEqual(fitRange(spans, [12, 13]), [95_000, 138_000])
  // Ordinary moves, even a doubling, are not unusual; nor is a chart of two points.
  assert.deepEqual(unusualPoints(spans.slice(0, 12)), [])
  assert.deepEqual(unusualPoints([{ high: 1, low: 1 }, { high: 1e9, low: 1e9 }]), [])
  const t = logTicks(95_000, 695_000_000)
  assert.equal(t.lo, 10_000)
  assert.equal(t.hi, 1_000_000_000)
  assert.deepEqual(t.ticks, [1e4, 1e5, 1e6, 1e7, 1e8, 1e9])
  // Two decades or fewer: 2× and 5× between the powers of ten.
  assert.deepEqual(logTicks(120, 900).ticks, [100, 200, 500, 1000])
})

test('only time charts have spans for the scale choice', () => {
  const [candle] = chartsOf([{ type: 'candle', title: 't', at: 0, interval: '1h', data: [
    { t: 1, open: 1, high: 2, low: 1, close: 2 }, { t: 2, open: 2, high: 3, low: 2, close: 3 },
  ] }])
  assert.deepEqual(spansOf(candle), [{ high: 2, low: 1 }, { high: 3, low: 2 }])
  const [bar] = chartsOf([{ type: 'bar', title: 't', at: 0, xKey: 'c', series: [{ key: 'v', label: 'v' }], data: [{ c: 'a', v: 1 }, { c: 'b', v: 2 }] }])
  assert.equal(spansOf(bar), null)
})
