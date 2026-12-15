// The built-in chat (owner only): its API, the reply stream's parser and
// the shaping of stored and streamed messages into what the Chat view shows.
// Unit tests in chat.test.ts; fixtures in chatFixtures.ts.

export type Scope = 'read' | 'memo' | 'propose'

export type Spend = { today_usd: number; cap_usd: number }

export type Conversation = {
  id: number
  title: string
  scope: Scope
  model: string
  created_at: string
  updated_at: string
  cost_usd: number
}

export type Overview = {
  configured: boolean
  model: string
  max_tool_calls: number
  spend: Spend
  conversations: Conversation[]
}

/** A Messages API content block, as stored. */
export type Block =
  | { type: 'text'; text: string }
  | { type: 'thinking'; thinking: string; signature?: string }
  | { type: 'tool_use'; id: string; name: string; input: Record<string, unknown> }
  | { type: 'tool_result'; tool_use_id: string; content: string; is_error?: boolean }
  | { type: string; [k: string]: unknown }

export type StoredMessage = { seq: number; role: 'user' | 'assistant'; content: Block[]; call_id: number | null; created_at: string }

export type Call = {
  id: number
  at: string
  model: string
  input_tokens: number
  output_tokens: number
  cache_write_tokens: number
  cache_read_tokens: number
  cost_usd: number
  stop_reason: string | null
}

export type Links = {
  memos: { id: number; subject: string; title: string; grounded: boolean }[]
  claims: { id: number; subject: string; key: string }[]
  proposals: { id: number; policy: string; accepted: boolean }[]
  agenda: { id: number; subject: string; kind: string; state: string }[]
}

export type ConversationView = {
  conversation: Conversation
  messages: StoredMessage[]
  calls: Call[]
  links: Links
  spend: Spend
  configured: boolean
}

export type TurnUsage = {
  calls: number
  tool_calls: number
  input_tokens: number
  output_tokens: number
  cache_write_tokens: number
  cache_read_tokens: number
  cost_usd: number
}

/** What a turn streams (the brain's `chat::Event`). */
export type ChatEvent =
  | { type: 'start'; conversation: number; scope: Scope; model: string }
  | { type: 'text'; text: string }
  | { type: 'thinking'; text: string }
  | { type: 'tool_use'; id: string; name: string; input: Record<string, unknown> }
  | { type: 'tool_result'; id: string; name: string; ok: boolean; content: string }
  | { type: 'done'; stop_reason: string; usage: TurnUsage; spend: Spend }
  | { type: 'error'; message: string; spend: Spend | null }

/** One row of the conversation as shown. */
export type Item =
  | { kind: 'user'; text: string }
  | { kind: 'assistant'; text: string }
  | { kind: 'thinking'; text: string }
  | { kind: 'tool'; id: string; name: string; input: Record<string, unknown>; result: ToolResult | null }
  | { kind: 'note'; text: string; tone: 'muted' | 'error' }

export type ToolResult = { ok: boolean; content: string; summary: string; json: unknown }

/** Splits Server-Sent Events out of arbitrary chunks of text. */
export class SseParser {
  private buf = ''
  private event = ''
  private data: string[] = []

  push(chunk: string): { event: string; data: string }[] {
    this.buf += chunk
    const out: { event: string; data: string }[] = []
    let n: number
    while ((n = this.buf.indexOf('\n')) >= 0) {
      const line = this.buf.slice(0, n).replace(/\r$/, '')
      this.buf = this.buf.slice(n + 1)
      if (line === '') {
        if (this.data.length) out.push({ event: this.event || 'message', data: this.data.join('\n') })
        this.event = ''
        this.data = []
      } else if (line.startsWith(':')) {
        // a keep-alive comment
      } else {
        const i = line.indexOf(':')
        const field = i < 0 ? line : line.slice(0, i)
        let value = i < 0 ? '' : line.slice(i + 1)
        if (value.startsWith(' ')) value = value.slice(1)
        if (field === 'event') this.event = value
        else if (field === 'data') this.data.push(value)
      }
    }
    return out
  }
}

/** Parses the stream's events; skips what isn't a known event. */
export function toEvents(raw: { event: string; data: string }[]): ChatEvent[] {
  const out: ChatEvent[] = []
  for (const r of raw) {
    try {
      const v = JSON.parse(r.data) as ChatEvent
      if (v && typeof v === 'object' && typeof v.type === 'string') out.push(v)
    } catch {
      // not JSON: ignore
    }
  }
  return out
}

const cut = (s: string, n: number) => (s.length > n ? `${s.slice(0, n - 1)}…` : s)

/** A tool result in a few words. */
export function summarize(ok: boolean, content: string): { summary: string; json: unknown } {
  let json: unknown = null
  try {
    json = JSON.parse(content)
  } catch {
    json = null
  }
  if (!ok) return { summary: cut(content.split('\n')[0] ?? '', 160), json }
  if (json && typeof json === 'object' && !Array.isArray(json)) {
    const o = json as Record<string, unknown>
    if (Array.isArray(o.items)) return { summary: `${o.items.length} ${typeof o.kind === 'string' ? o.kind : 'items'}`, json }
    if (o.status === 'awaiting_approval') return { summary: 'Waiting for the owner’s approval', json }
    const keys = Object.keys(o)
    return { summary: keys.length ? cut(keys.slice(0, 5).join(', '), 160) : 'Done', json }
  }
  return { summary: json == null ? cut(content.split('\n')[0] ?? '', 160) : 'Done', json }
}

/** A tool call's arguments on one line. */
export function argsLine(name: string, input: Record<string, unknown>): string {
  if (name === 'run' && typeof input.action === 'string') {
    const a = input.args && typeof input.args === 'object' ? JSON.stringify(input.args) : ''
    return cut(`${input.action}${a && a !== '{}' ? ` ${a}` : ''}`, 120)
  }
  if ((name === 'find' || name === 'describe') && typeof input.kind === 'string') {
    const rest = Object.entries(input)
      .filter(([k]) => k !== 'kind')
      .map(([k, v]) => `${k}=${typeof v === 'string' ? v : JSON.stringify(v)}`)
      .join(' ')
    return cut(`${input.kind}${rest ? ` ${rest}` : ''}`, 120)
  }
  const s = JSON.stringify(input)
  return s === '{}' ? '' : cut(s, 120)
}

function result(ok: boolean, content: string): ToolResult {
  return { ok, content, ...summarize(ok, content) }
}

/** The stored conversation as rows: text, reasoning notes, each tool call
 * with its result beside it. */
export function historyItems(messages: StoredMessage[]): Item[] {
  const items: Item[] = []
  const tools = new Map<string, Extract<Item, { kind: 'tool' }>>()
  for (const m of messages) {
    for (const b of m.content) {
      if (b.type === 'text' && typeof b.text === 'string') {
        items.push({ kind: m.role === 'user' ? 'user' : 'assistant', text: b.text })
      } else if (b.type === 'thinking' && typeof b.thinking === 'string' && b.thinking.trim()) {
        items.push({ kind: 'thinking', text: b.thinking })
      } else if (b.type === 'tool_use') {
        const t = b as Extract<Block, { type: 'tool_use' }>
        const row: Extract<Item, { kind: 'tool' }> = { kind: 'tool', id: t.id, name: t.name, input: t.input ?? {}, result: null }
        tools.set(t.id, row)
        items.push(row)
      } else if (b.type === 'tool_result') {
        const r = b as Extract<Block, { type: 'tool_result' }>
        const row = tools.get(r.tool_use_id)
        const content = typeof r.content === 'string' ? r.content : JSON.stringify(r.content)
        if (row) row.result = result(r.is_error !== true, content)
      }
    }
  }
  return items
}

export type Note = Extract<Item, { kind: 'note' }>

/** Why a turn ended early, in plain words: its error, or a stop reason worth
 * saying (`null` for the rest and for other events). The brain never stores
 * these, so the view keeps the turn's note shown after the history reloads. */
export function turnNote(e: ChatEvent): Note | null {
  if (e.type === 'error') return { kind: 'note', tone: 'error', text: e.message }
  if (e.type !== 'done') return null
  switch (e.stop_reason) {
    case 'tool_limit':
      return { kind: 'note', tone: 'muted', text: 'Stopped: this turn used all its tool calls.' }
    case 'call_limit':
      return { kind: 'note', tone: 'muted', text: "This reply stopped: it made too many attempts that couldn't run." }
    case 'max_tokens':
      return { kind: 'note', tone: 'muted', text: 'The reply was cut off at its length limit.' }
    default:
      return null
  }
}

/** Folds one streamed event into the rows (a new array). */
export function applyEvent(items: Item[], e: ChatEvent): Item[] {
  const next = items.slice()
  const last = next[next.length - 1]
  switch (e.type) {
    case 'text':
      if (last?.kind === 'assistant') next[next.length - 1] = { ...last, text: last.text + e.text }
      else next.push({ kind: 'assistant', text: e.text })
      return next
    case 'thinking':
      if (last?.kind === 'thinking') next[next.length - 1] = { ...last, text: last.text + e.text }
      else next.push({ kind: 'thinking', text: e.text })
      return next
    case 'tool_use':
      next.push({ kind: 'tool', id: e.id, name: e.name, input: e.input ?? {}, result: null })
      return next
    case 'tool_result': {
      const i = next.findLastIndex((x) => x.kind === 'tool' && x.id === e.id && x.result == null)
      if (i >= 0) next[i] = { ...(next[i] as Extract<Item, { kind: 'tool' }>), result: result(e.ok, e.content) }
      return next
    }
    case 'done':
    case 'error': {
      const note = turnNote(e)
      if (note) next.push(note)
      return next
    }
    default:
      return next
  }
}

/** A model id in words: claude-sonnet-5-5 → Claude Sonnet 5.5. */
export function modelName(id: string): string {
  const m = /^claude-([a-z]+)-(\d+)(?:-(\d+))?$/.exec(id)
  if (!m) return id
  return `Claude ${m[1][0].toUpperCase()}${m[1].slice(1)} ${m[2]}${m[3] ? `.${m[3]}` : ''}`
}

export const dollars = (v: number) => (v >= 100 ? `$${v.toFixed(0)}` : v > 0 && v < 0.01 ? `$${v.toFixed(4)}` : `$${v.toFixed(2)}`)

export const SCOPES: { scope: Scope; label: string; about: string }[] = [
  { scope: 'read', label: 'Read', about: 'Looks things up only' },
  { scope: 'memo', label: 'Memo', about: 'Also claims agenda items and writes memos' },
  { scope: 'propose', label: 'Propose', about: 'Also proposes paper policies and enters models' },
]

async function call<T>(method: string, path: string, token: string, body?: unknown): Promise<T> {
  const r = await fetch(`/api${path}`, {
    method,
    headers: { authorization: `Bearer ${token}`, ...(body !== undefined ? { 'content-type': 'application/json' } : {}) },
    body: body !== undefined ? JSON.stringify(body) : undefined,
  })
  const v = await r.json().catch(() => null)
  if (!r.ok) throw new ChatHttpError(r.status, r.status === 401 || r.status === 403 ? 'The owner token was not accepted.' : (v?.error ?? `HTTP ${r.status}`))
  return v as T
}

export class ChatHttpError extends Error {
  status: number
  constructor(status: number, message: string) {
    super(message)
    this.status = status
  }
}

export const chatApi = {
  overview: (token: string) => call<Overview>('GET', '/chat', token),
  conversation: (token: string, id: number) => call<ConversationView>('GET', `/chat/conversations/${id}`, token),
  create: (token: string, scope: Scope) => call<{ conversation: Conversation }>('POST', '/chat/conversations', token, { scope }),
  /** Sends a message and calls `on` with each event as it arrives. Aborting
   * the signal closes the stream, which stops the turn in the brain. */
  async send(token: string, id: number, text: string, on: (e: ChatEvent) => void, signal?: AbortSignal): Promise<void> {
    const r = await fetch(`/api/chat/conversations/${id}/messages`, {
      method: 'POST',
      headers: { authorization: `Bearer ${token}`, 'content-type': 'application/json', accept: 'text/event-stream' },
      body: JSON.stringify({ text }),
      signal,
    })
    if (!r.ok || !r.body) {
      const v = await r.json().catch(() => null)
      throw new ChatHttpError(r.status, r.status === 401 || r.status === 403 ? 'The owner token was not accepted.' : (v?.error ?? `HTTP ${r.status}`))
    }
    const reader = r.body.pipeThrough(new TextDecoderStream()).getReader()
    const sse = new SseParser()
    for (;;) {
      const { value, done } = await reader.read()
      if (done) break
      for (const e of toEvents(sse.push(value))) on(e)
    }
  },
}
