// node --test src/chat.test.ts (Node strips the types itself).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { SseParser, applyEvent, argsLine, dollars, historyItems, modelName, summarize, toEvents, turnNote, type ChatEvent, type Item } from './chat.ts'
import * as fx from './chatFixtures.ts'

test('the stream parser splits events across arbitrary chunks', () => {
  const body = fx.sseBody(fx.turnEvents)
  const p = new SseParser()
  const raw = []
  for (let i = 0; i < body.length; i += 7) raw.push(...p.push(body.slice(i, i + 7)))
  const events = toEvents(raw)
  assert.deepEqual(events, fx.turnEvents)
  // CRLF line ends, comments and junk data are tolerated.
  const q = new SseParser()
  assert.deepEqual(toEvents(q.push('event: text\r\ndata: {"type":"text","text":"a"}\r\n\r\n: ping\n\ndata: not json\n\n')), [{ type: 'text', text: 'a' }])
  // Multi-line data joins with a newline.
  assert.deepEqual(new SseParser().push('data: a\ndata: b\n\n'), [{ event: 'message', data: 'a\nb' }])
})

test('streamed events fold into rows: text joins, the tool call gets its result', () => {
  let items: Item[] = [{ kind: 'user', text: 'File a memo' }]
  for (const e of fx.turnEvents) items = applyEvent(items, e)
  assert.deepEqual(
    items.map((i) => i.kind),
    ['user', 'thinking', 'assistant', 'tool', 'assistant'],
  )
  assert.equal((items[2] as { text: string }).text, 'I will try to file it.')
  const tool = items[3] as Extract<Item, { kind: 'tool' }>
  assert.equal(tool.name, 'run')
  assert.equal(tool.result?.ok, false)
  assert.equal(tool.result?.summary, 'memo.submit needs the memo scope; this caller has read')
  // Folding never mutates the array it was given.
  const before = [{ kind: 'assistant', text: 'a' } as Item]
  const after = applyEvent(before, { type: 'text', text: 'b' })
  assert.equal((before[0] as { text: string }).text, 'a')
  assert.equal((after[0] as { text: string }).text, 'ab')
  // Errors and the tool limit become notes.
  assert.deepEqual(applyEvent([], { type: 'error', message: 'Cap reached', spend: null }), [{ kind: 'note', tone: 'error', text: 'Cap reached' }])
  const limit = applyEvent([], { type: 'done', stop_reason: 'tool_limit', usage: fx.turnEvents[7].type === 'done' ? fx.turnEvents[7].usage : ({} as never), spend: { today_usd: 1, cap_usd: 5 } })
  assert.equal(limit[0].kind, 'note')
})

test('stored messages become rows with each result beside its call', () => {
  const items = historyItems(fx.conversation7.messages)
  assert.deepEqual(
    items.map((i) => i.kind),
    ['user', 'thinking', 'assistant', 'tool', 'assistant'],
  )
  const tool = items[3] as Extract<Item, { kind: 'tool' }>
  assert.equal(tool.result?.ok, true)
  assert.equal(tool.result?.summary, '2 agenda')
  const json = tool.result ? (tool.result.json as { items: unknown[] }) : { items: [] }
  assert.equal(json.items.length, 2)
  // An empty thinking block (display omitted) shows nothing.
  assert.equal(historyItems([{ seq: 0, role: 'assistant', content: [{ type: 'thinking', thinking: '', signature: 's' }], call_id: 1, created_at: '' }]).length, 0)
})

test('summaries and argument lines stay short and plain', () => {
  assert.equal(summarize(true, '{"kind":"pools","items":[1,2,3]}').summary, '3 pools')
  assert.equal(summarize(true, '{"status":"awaiting_approval","approval":9}').summary, 'Waiting for the owner’s approval')
  assert.equal(summarize(true, '{"claimed":true,"item":{}}').summary, 'claimed, item')
  assert.equal(summarize(true, 'not json\n[cut]').summary, 'not json')
  assert.ok(summarize(false, 'x'.repeat(400)).summary.endsWith('…'))
  assert.equal(argsLine('find', { kind: 'agenda', limit: 5 }), 'agenda limit=5')
  assert.equal(argsLine('run', { action: 'agenda.claim', args: { id: 3 } }), 'agenda.claim {"id":3}')
  assert.equal(argsLine('status', {}), '')
  assert.equal(dollars(0.42), '$0.42')
  assert.equal(dollars(5), '$5.00')
  assert.equal(dollars(0.0057), '$0.0057')
  assert.equal(dollars(0), '$0.00')
  assert.equal(modelName('claude-sonnet-5-5'), 'Claude Sonnet 5.5')
  assert.equal(modelName('claude-sonnet-5'), 'Claude Sonnet 5')
  assert.equal(modelName('other'), 'other')
})

// Review 20261208-114631, F10: what ends a turn early becomes a note the view
// keeps after the stored history reloads (it is never stored).
test('the end of a turn becomes a note in plain words, or none', () => {
  const usage = { calls: 16, tool_calls: 3, input_tokens: 1, output_tokens: 1, cache_write_tokens: 0, cache_read_tokens: 0, cost_usd: 0.01 }
  const spend = { today_usd: 1, cap_usd: 5 }
  const done = (stop_reason: string): ChatEvent => ({ type: 'done', stop_reason, usage, spend })
  assert.deepEqual(turnNote(done('call_limit')), { kind: 'note', tone: 'muted', text: "This reply stopped: it made too many attempts that couldn't run." })
  assert.deepEqual(turnNote(done('tool_limit')), { kind: 'note', tone: 'muted', text: 'Stopped: this turn used all its tool calls.' })
  assert.deepEqual(turnNote(done('max_tokens')), { kind: 'note', tone: 'muted', text: 'The reply was cut off at its length limit.' })
  assert.equal(turnNote(done('end_turn')), null)
  assert.deepEqual(turnNote({ type: 'error', message: 'The daily cap is reached.', spend: null }), { kind: 'note', tone: 'error', text: 'The daily cap is reached.' })
  assert.equal(turnNote({ type: 'text', text: 'hi' }), null)
  // applyEvent adds the same note.
  assert.deepEqual(applyEvent([], done('call_limit')), [turnNote(done('call_limit'))])
})
