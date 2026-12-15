// Chat fixtures in the API's shapes, for chat.test.ts and e2e/chat.spec.ts.
import type { ChatEvent, ConversationView, Overview } from './chat.ts'

export const POOL = 'BonkPoo1111111111111111111111111111111111111'

export const overview: Overview = {
  configured: true,
  model: 'claude-sonnet-5-5',
  max_tool_calls: 12,
  spend: { today_usd: 0.42, cap_usd: 5 },
  conversations: [
    { id: 7, title: 'Which pools are hot?', scope: 'read', model: 'claude-sonnet-5-5', created_at: '2026-12-08T10:00:00Z', updated_at: '2026-12-08T10:05:00Z', cost_usd: 0.0123 },
    { id: 6, title: 'Write a memo on BONK', scope: 'memo', model: 'claude-sonnet-5-5', created_at: '2026-12-08T09:00:00Z', updated_at: '2026-12-08T09:10:00Z', cost_usd: 0.031 },
  ],
}

export const conversation7: ConversationView = {
  conversation: overview.conversations[0],
  messages: [
    { seq: 0, role: 'user', content: [{ type: 'text', text: 'Which pools are hot?' }], call_id: null, created_at: '2026-12-08T10:00:00Z' },
    {
      seq: 1,
      role: 'assistant',
      content: [
        { type: 'thinking', thinking: 'The agenda lists hot pools.', signature: 'sig' },
        { type: 'text', text: 'Let me check the agenda.' },
        { type: 'tool_use', id: 'toolu_1', name: 'find', input: { kind: 'agenda', limit: 5 } },
      ],
      call_id: 1,
      created_at: '2026-12-08T10:00:02Z',
    },
    {
      seq: 2,
      role: 'user',
      content: [{ type: 'tool_result', tool_use_id: 'toolu_1', content: JSON.stringify({ kind: 'agenda', items: [{ id: 3, subject: `pool:${POOL}` }, { id: 4, subject: 'market' }] }) }],
      call_id: null,
      created_at: '2026-12-08T10:00:03Z',
    },
    { seq: 3, role: 'assistant', content: [{ type: 'text', text: 'Two items are open; BONK / SOL leads.' }], call_id: 2, created_at: '2026-12-08T10:00:05Z' },
  ],
  calls: [
    { id: 1, at: '2026-12-08T10:00:02Z', model: 'claude-sonnet-5-5', input_tokens: 2400, output_tokens: 90, cache_write_tokens: 0, cache_read_tokens: 0, cost_usd: 0.0057, stop_reason: 'tool_use' },
    { id: 2, at: '2026-12-08T10:00:05Z', model: 'claude-sonnet-5-5', input_tokens: 2600, output_tokens: 60, cache_write_tokens: 0, cache_read_tokens: 2300, cost_usd: 0.0066, stop_reason: 'end_turn' },
  ],
  links: { memos: [], claims: [], proposals: [], agenda: [{ id: 3, subject: `pool:${POOL}`, kind: 'hot', state: 'open' }] },
  spend: overview.spend,
  configured: true,
}

/** A turn that tries to write in a read-scope conversation. */
export const turnEvents: ChatEvent[] = [
  { type: 'start', conversation: 7, scope: 'read', model: 'claude-sonnet-5-5' },
  { type: 'thinking', text: 'A memo needs the memo scope.' },
  { type: 'text', text: 'I will try ' },
  { type: 'text', text: 'to file it.' },
  { type: 'tool_use', id: 'toolu_2', name: 'run', input: { action: 'memo.submit', args: { memo: { subject: 'market', title: 'Quiet day' } } } },
  { type: 'tool_result', id: 'toolu_2', name: 'run', ok: false, content: 'memo.submit needs the memo scope; this caller has read' },
  { type: 'text', text: 'This conversation can only read. Start one with the memo scope to write memos.' },
  { type: 'done', stop_reason: 'end_turn', usage: { calls: 2, tool_calls: 1, input_tokens: 5000, output_tokens: 140, cache_write_tokens: 0, cache_read_tokens: 0, cost_usd: 0.0114 }, spend: { today_usd: 0.4314, cap_usd: 5 } },
]

/** The same events as the brain sends them (Server-Sent Events). */
export function sseBody(events: ChatEvent[]): string {
  return events.map((e) => `event: ${e.type}\ndata: ${JSON.stringify(e)}\n\n`).join('') + ': keep-alive\n\n'
}

/** Conversation 8 as stored after `turnEvents` (a new read-scope conversation). */
export const conversation8: ConversationView = {
  conversation: { id: 8, title: 'File a memo on the quiet day', scope: 'read', model: 'claude-sonnet-5-5', created_at: '2026-12-08T11:00:00Z', updated_at: '2026-12-08T11:00:04Z', cost_usd: 0.0114 },
  messages: [
    { seq: 0, role: 'user', content: [{ type: 'text', text: 'File a memo on the quiet day' }], call_id: null, created_at: '2026-12-08T11:00:00Z' },
    {
      seq: 1,
      role: 'assistant',
      content: [
        { type: 'thinking', thinking: 'A memo needs the memo scope.', signature: 'sig' },
        { type: 'text', text: 'I will try to file it.' },
        { type: 'tool_use', id: 'toolu_2', name: 'run', input: { action: 'memo.submit', args: { memo: { subject: 'market', title: 'Quiet day' } } } },
      ],
      call_id: 3,
      created_at: '2026-12-08T11:00:02Z',
    },
    { seq: 2, role: 'user', content: [{ type: 'tool_result', tool_use_id: 'toolu_2', content: 'memo.submit needs the memo scope; this caller has read', is_error: true }], call_id: null, created_at: '2026-12-08T11:00:02Z' },
    { seq: 3, role: 'assistant', content: [{ type: 'text', text: 'This conversation can only read. Start one with the memo scope to write memos.' }], call_id: 4, created_at: '2026-12-08T11:00:04Z' },
  ],
  calls: [],
  links: { memos: [], claims: [], proposals: [], agenda: [] },
  spend: { today_usd: 0.4314, cap_usd: 5 },
  configured: true,
}
