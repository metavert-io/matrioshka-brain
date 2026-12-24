// Ask the Brain (ask/ask.ts, ask/format.ts): the answer's formatting (only
// what it allows becomes anything but text), the stream read across chunks,
// the quota line, the panel's states and their words, and where evidence leads.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { SseParser } from '../chat.ts'
import { tokenUrl,
  answerOf,
  applyEvent,
  buttonShown,
  chartOf,
  evidenceTarget,
  liveTurn,
  panelState,
  quotaLine,
  refusalWords,
  resetWords,
  shareWords,
  startLive,
  stateWords,
  toEvents,
  withQuota,
  type AskEvent,
} from './ask/ask.ts'
import { flaggedNumber, parseAnswer, plainText, type Block, type Inline } from './ask/format.ts'
import * as fx from './ask/askFixtures.ts'

const NOW = Date.UTC(2026, 11, 18, 18, 0, 0)

/** Every inline node in the blocks, nested ones too. */
function nodes(blocks: Block[]): Inline[] {
  const out: Inline[] = []
  const walk = (c: Inline[]) => {
    for (const x of c) {
      out.push(x)
      if (x.t === 'bold' || x.t === 'link') walk(x.c)
    }
  }
  for (const b of blocks) {
    if (b.t === 'p' || b.t === 'h') walk(b.c)
    if (b.t === 'ul' || b.t === 'ol') b.items.forEach(walk)
  }
  return out
}

test('HTML and script tags stay text', () => {
  const b = parseAnswer('Hello <script>alert(1)</script> and <img src=x onerror=alert(1)> <b>bold?</b>')
  assert.equal(b.length, 1)
  const n = nodes(b)
  assert.ok(n.every((x) => x.t === 'text'))
  assert.equal(plainText(b), 'Hello <script>alert(1)</script> and <img src=x onerror=alert(1)> <b>bold?</b>')
})

test('images become their words, and links elsewhere lose the link', () => {
  const b = parseAnswer('See ![the chart](https://evil.example/x.png) and [your prize](https://evil.example/claim) or [this](javascript:alert(1)) or [that](//evil.example)')
  const n = nodes(b)
  assert.ok(!n.some((x) => x.t === 'link'), 'no link survives')
  assert.equal(plainText(b), 'See the chart and your prize or this or that')
})

test('links to the site’s own pages are kept', () => {
  const b = parseAnswer('Open [the Brain Cam](#/braincam) or [the check](#/check/9HXPduckc1ubMintAddress1111111111111qfXk).')
  const links = nodes(b).filter((x) => x.t === 'link')
  assert.deepEqual(
    links.map((l) => (l.t === 'link' ? l.href : '')),
    ['#/braincam', '#/check/9HXPduckc1ubMintAddress1111111111111qfXk'],
  )
  // Not a page path: a hash with a script, or quotes.
  assert.ok(!nodes(parseAnswer('[x](#/a"onmouseover=1)')).some((x) => x.t === 'link'))
  assert.ok(!nodes(parseAnswer('[x](#javascript:alert(1))')).some((x) => x.t === 'link'))
})

test('citations: only the evidence ids listed, several in one marker', () => {
  const b = parseAnswer('It grew [e1] and fell [e1, e3] then [e9].', { cites: ['e1', 'e3'] })
  const cites = nodes(b).filter((x) => x.t === 'cite')
  assert.deepEqual(
    cites.map((c) => (c.t === 'cite' ? c.id : '')),
    ['e1', 'e1', 'e3'],
  )
  assert.ok(!plainText(b).includes('[e9]'))
  // Not a citation: [e1](link) is a link's words.
  assert.equal(nodes(parseAnswer('[e1](https://x.example)', { cites: ['e1'] })).filter((x) => x.t === 'cite').length, 0)
})

test('lists, numbered lists, bold, code and headings', () => {
  const b = parseAnswer('## What it found\nFirst line\nsecond line\n\n- **$DUCK** grew\n- $OTTER held\n  steady\n\n1. one\n2. two\n\nUse `#/check`.')
  assert.deepEqual(
    b.map((x) => x.t),
    ['h', 'p', 'ul', 'ol', 'p'],
  )
  const ul = b[2] as Extract<Block, { t: 'ul' }>
  assert.equal(ul.items.length, 2)
  assert.equal(ul.items[0][0].t, 'bold')
  assert.equal(plainText([{ t: 'p', c: ul.items[1] }]), '$OTTER held steady')
  assert.equal(plainText([b[1]]), 'First line second line')
  assert.ok(nodes([b[4]]).some((x) => x.t === 'code'))
})

test('a chart block is dropped, another code block stays plain text', () => {
  const b = parseAnswer('Before\n```chart\n{"type":"bar"}\n```\nAfter\n```\n<b>raw</b>\n```')
  assert.deepEqual(
    b.map((x) => x.t),
    ['p', 'p', 'pre'],
  )
  assert.equal((b[2] as { v: string }).v, '<b>raw</b>')
})

test('flagged numbers are marked where they stand alone', () => {
  const b = parseAnswer('It had 4,000 trades, not 14,000 or 4,0001, and 42% of 142%.', { flagged: ['4,000', '42%'] })
  const flags = nodes(b).filter((x) => x.t === 'flag')
  assert.deepEqual(
    flags.map((f) => (f.t === 'flag' ? f.v : '')),
    ['4,000', '42%'],
  )
  assert.equal(flaggedNumber('1,200 SOL (not in what it read)'), '1,200')
  assert.equal(flaggedNumber('42%'), '42%')
  assert.equal(flaggedNumber('nothing'), null)
})

test('the stream reads across chunk boundaries and keeps every event', () => {
  const body = fx.streamed(NOW)
  const sse = new SseParser()
  const got: AskEvent[] = []
  for (let i = 0; i < body.length; i += 7) got.push(...toEvents(sse.push(body.slice(i, i + 7))))
  assert.deepEqual(
    got.map((e) => e.type),
    ['start', 'step', 'step', 'delta', 'delta', 'answer', 'done'],
  )
  let l = startLive('Which of today’s graduates kept the most of their pool?', null, null)
  for (const e of got.slice(0, 5)) l = applyEvent(l, e)
  assert.equal(l.preview, 'Two of today’s graduates kept most of their pool…')
  assert.deepEqual(l.steps, ['Reading today’s graduates', 'Reading $DUCKCLUB’s card'])
  assert.equal(l.conversation, 12)
  for (const e of got.slice(5)) l = applyEvent(l, e)
  assert.equal(l.preview, '')
  assert.equal(l.answer?.evidence.length, 2)
  // The stored answer's old-style chart is read as a list of one.
  assert.equal(l.answer?.charts.length, 1)
  assert.equal(l.answer?.charts[0].data.length, 3)
  assert.equal(l.quota?.you?.left, 3)
  assert.equal(l.done, true)
  const t = liveTurn(l, NOW)
  assert.equal(t.state, 'done')
  assert.equal(t.id, 41)
  assert.equal(withQuota(fx.ready(NOW), l.quota).you?.left, 3)
})

test('reset drops the preview; an error ends the ask', () => {
  let l = startLive('q', null, 3)
  l = applyEvent(l, { type: 'delta', text: 'draft' })
  l = applyEvent(l, { type: 'reset' })
  assert.equal(l.preview, '')
  const [e] = toEvents([{ event: 'error', data: JSON.stringify({ message: 'It stopped.' }) }])
  l = applyEvent(l, e)
  assert.equal(l.error, 'It stopped.')
  assert.equal(liveTurn(l, NOW).state, 'failed')
  // Unknown events and unreadable data are skipped.
  assert.deepEqual(toEvents([{ event: 'thinking', data: '{}' }, { event: 'step', data: 'not json' }]), [])
})

test('answerOf reads a stored turn; charts need two points of numbers', () => {
  const a = answerOf({ answer: 'Stored text', evidence: [{ id: 'e1', kind: 'coin', label: 'x' }, null], flagged: 'nope' })
  assert.equal(a.text, 'Stored text')
  assert.equal(a.evidence.length, 1)
  assert.deepEqual(a.flagged, [])
  assert.deepEqual(a.charts, [])
  assert.equal(chartOf({ type: 'pie', data: [] }), null)
  assert.equal(chartOf({ type: 'bar', title: 't', data: [{ label: 'a', value: 1 }] }), null)
  assert.equal(chartOf({ type: 'line', title: 't', data: [{ label: 'a', value: 1 }, { label: 'b', value: 'x' }, { label: 'c', value: 3 }] })?.data.length, 2)
})

test('the quota line, in words', () => {
  assert.equal(quotaLine(fx.ready(NOW)), 'Today, site-wide: 312 of 400 asks left · Your wallet: 4 of 5 (you hold 1.23% of MATRIOSHKA)')
  assert.equal(quotaLine(fx.signedOut(NOW)), 'Today, site-wide: 312 of 400 asks left')
  assert.equal(quotaLine(fx.tester(NOW)), 'Today, site-wide: 312 of 400 asks left · Your wallet: 18 of 20 (on the test list)')
  assert.equal(quotaLine(fx.notHolder(NOW)), 'Today, site-wide: 312 of 400 asks left · Your wallet: no asks yet')
  assert.equal(shareWords(0.004), 'less than 0.01%')
  assert.equal(shareWords(12.345), '12.3%')
  assert.equal(shareWords(0), '0%')
})

test('the panel’s states, and the button', () => {
  assert.equal(panelState(undefined), 'loading')
  assert.equal(panelState(null, 'HTTP 502'), 'error')
  assert.equal(panelState(fx.ready(NOW)), 'ready')
  assert.equal(panelState(fx.signedOut(NOW)), 'signed_out')
  assert.equal(panelState(fx.notHolder(NOW)), 'not_holder')
  assert.equal(panelState(fx.walletUsed(NOW)), 'wallet_used')
  assert.equal(panelState(fx.siteUsed(NOW)), 'site_used')
  assert.equal(panelState(fx.budgetUsed(NOW)), 'budget_used')
  assert.equal(panelState(fx.closed(NOW)), 'closed')
  assert.equal(panelState(fx.testClosed(NOW)), 'test_closed')
  assert.equal(panelState(fx.tester(NOW)), 'ready')
  // A tester while it's off: still closed (the brain refuses every ask then).
  assert.equal(panelState({ ...fx.tester(NOW), mode: 'off' }), 'closed')
  assert.equal(buttonShown(fx.ready(NOW)), true)
  assert.equal(buttonShown(fx.signedOut(NOW)), true)
  assert.equal(buttonShown(fx.closed(NOW)), false)
  assert.equal(buttonShown(fx.testClosed(NOW)), false)
  assert.equal(buttonShown(fx.tester(NOW)), true)
  assert.equal(buttonShown(null), false)
})

test('the words for each state; no dollar figures anywhere', () => {
  const states = [fx.closed, fx.testClosed, fx.signedOut, fx.notHolder, fx.siteUsed, fx.budgetUsed, fx.walletUsed].map((f) => f(NOW))
  for (const i of states) {
    const w = stateWords(i, panelState(i), NOW, 'America/New_York')
    assert.ok(w, `words for ${panelState(i)}`)
    assert.ok(!/\$\d|USD|dollar|budget/i.test(`${w.title} ${w.text}`), `no money talk: ${w.title} ${w.text}`)
  }
  assert.match(stateWords(fx.notHolder(NOW), 'not_holder', NOW)!.text, /100,000 MATRIOSHKA/)
  // Without the token, the panel says what it takes, kindly, and where to get it.
  const out = stateWords(fx.signedOut(NOW), 'signed_out', NOW)!
  assert.match(out.text, /holding or staking at least 100,000 MATRIOSHKA gets at least one ask a day, and more with a bigger share/)
  const nh = stateWords(fx.notHolder(NOW), 'not_holder', NOW)!
  assert.equal(nh.title, 'You need MATRIOSHKA to ask')
  assert.match(nh.text, /more asks each day/)
  assert.equal(tokenUrl(fx.signedOut(NOW)), 'https://pump.fun/coin/9HPjA1uhgKdtGet6DRQaKX7LRNGRKpTEH7M9bcNEpump')
  assert.equal(tokenUrl({ ...fx.signedOut(NOW), token: { mint: 'not an address', min_hold: 1 } }), null)
  assert.match(stateWords({ ...fx.signedOut(NOW), token: null }, 'signed_out', NOW)!.text, /some MATRIOSHKA/)
  assert.match(stateWords(fx.walletUsed(NOW), 'wallet_used', NOW, 'America/New_York')!.text, /5 asks a day.*at 7:00 PM your time \(00:00 UTC\)/)
  assert.equal(stateWords(fx.ready(NOW), 'ready', NOW), null)
})

test('when the asks come back', () => {
  const midnight = Date.UTC(2026, 11, 19)
  assert.equal(resetWords(midnight, NOW, 'America/New_York'), 'at 7:00 PM your time (00:00 UTC)')
  assert.equal(resetWords(midnight, midnight - 30 * 60_000), 'in 30 minutes')
  assert.equal(resetWords(midnight, midnight - 20_000), 'in a minute')
  assert.equal(resetWords(null, NOW), 'at 00:00 UTC')
})

test('refusals in plain words', () => {
  assert.equal(refusalWords(403, 'wallet_limit', null), 'This wallet has used its asks for today.')
  assert.equal(refusalWords(403, 'not_holder', 'Asking needs at least 100,000 MATRIOSHKA.'), 'Asking needs at least 100,000 MATRIOSHKA.')
  assert.equal(refusalWords(401, null, 'HTTP 401'), 'Sign in with your wallet to ask.')
  assert.match(refusalWords(502, null, null), /had a problem answering \(HTTP 502\)/)
})

test('evidence leads to the card or page it came from', () => {
  assert.deepEqual(evidenceTarget({ id: 'e1', kind: 'coin', ref: fx.POOL, label: '$DUCK' }), { open: { kind: 'coin', pool: fx.POOL } })
  assert.deepEqual(evidenceTarget({ id: 'e2', kind: 'check', ref: fx.MINT, label: 'check' }), { href: `#/check/${fx.MINT}` })
  assert.deepEqual(evidenceTarget({ id: 'e3', kind: 'research', ref: '14', label: 'Round 14' }), { open: { kind: 'memo', round: 14 } })
  assert.deepEqual(evidenceTarget({ id: 'e4', kind: 'vote', label: 'The vote' }), { href: '#/holders' })
  assert.deepEqual(evidenceTarget({ id: 'e5', kind: 'today', label: 'Today' }), { open: { kind: 'today' } })
  assert.equal(evidenceTarget({ id: 'e6', kind: 'query', label: 'A count' }), null)
  // A ref that isn't an address opens nothing (never a link built from anyone's text).
  assert.equal(evidenceTarget({ id: 'e7', kind: 'coin', ref: 'javascript:alert(1)', label: 'x' }), null)
})

test('a tester whose wallet couldn’t be read is told why, not that its asks are used', () => {
  const why = 'The brain couldn’t read your MATRIOSHKA from Solana just now; try again in a minute.'
  const info = { ...fx.tester(NOW), you: { ...fx.tester(NOW).you!, allowance: 0, used: 0, left: 0, eligible: false, why } }
  assert.equal(panelState(info), 'wallet_used')
  assert.deepEqual(stateWords(info, 'wallet_used', NOW, 'UTC'), { title: 'This wallet can’t ask just now', text: why })
  // A wallet that really used its asks still hears that.
  assert.match(stateWords(fx.walletUsed(NOW), 'wallet_used', NOW, 'UTC')!.title, /used today’s asks/)
})
