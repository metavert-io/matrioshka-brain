import { useCallback, useEffect, useRef, useState, type FormEvent, type KeyboardEvent } from 'react'
import { Attribution, Badge, BasisTag, Meter, Notice, PageHeader } from '../components/ui'
import { plainError } from '../states'
import { when } from '../format'
import {
  ChatHttpError,
  SCOPES,
  applyEvent,
  argsLine,
  chatApi,
  dollars,
  historyItems,
  modelName,
  turnNote,
  type ConversationView,
  type Item,
  type Links,
  type Note,
  type Overview,
  type Scope,
  type Spend,
} from '../chat'

const TOKEN_KEY = 'mb.owner_token'
const button = 'rounded-[3px] border px-3 py-1.5 text-sm transition-[transform,background-color] active:translate-y-px disabled:opacity-50'
const plain = `${button} border-line hover:bg-surface`
const primary = `${button} border-transparent bg-ink text-bg`
const input = 'w-full min-w-0 rounded-[3px] border border-line bg-bg px-2.5 py-1.5 text-sm'

/** The built-in chat (owner only): the brain's assistant, using the same four
 * tools agents use, at the scope picked for each conversation. */
export function Chat() {
  const [token, setToken] = useState(() => sessionStorage.getItem(TOKEN_KEY) ?? '')
  const [draftToken, setDraftToken] = useState('')
  const [overview, setOverview] = useState<Overview | null>(null)
  const [refused, setRefused] = useState<string | null>(null)
  // Any other failure to load (the brain down, a server error): the token stays.
  const [failed, setFailed] = useState<string | null>(null)
  const [selected, setSelected] = useState<number | null>(null)
  const [scope, setScope] = useState<Scope>('read')
  // Each conversation's last turn's note (its error, a stop, a limit). The
  // brain never stores these, so they are kept here, shown below the history,
  // until that conversation's next message.
  const [notes, setNotes] = useState<Record<number, Note>>({})
  const setNote = useCallback(
    (cid: number, note: Note | null) =>
      setNotes((m) => {
        if (!note && !(cid in m)) return m
        const next = { ...m }
        if (note) next[cid] = note
        else delete next[cid]
        return next
      }),
    [],
  )

  // Bumped to read the list and spend again (after a turn).
  const [reloads, setReloads] = useState(0)
  const loadOverview = useCallback(() => setReloads((n) => n + 1), [])

  useEffect(() => {
    if (!token) return
    let live = true
    chatApi.overview(token).then(
      (v) => {
        if (!live) return
        setOverview(v)
        setRefused(null)
        setFailed(null)
      },
      (e: unknown) => {
        if (!live) return
        const text = e instanceof Error ? e.message : String(e)
        if (e instanceof ChatHttpError && (e.status === 401 || e.status === 403)) {
          setRefused(text)
          setOverview(null)
        } else setFailed(text)
      },
    )
    return () => {
      live = false
    }
  }, [token, reloads])

  const signIn = (e: FormEvent) => {
    e.preventDefault()
    const t = draftToken.trim()
    if (!t) return
    sessionStorage.setItem(TOKEN_KEY, t)
    setToken(t)
    setDraftToken('')
  }

  return (
    <>
      <PageHeader
        title="Chat"
        note="Ask the brain. Its assistant uses the same four tools agents use, with the permissions you pick for each conversation; every tool call shows below its message. Owner only."
      >
        <BasisTag basis="paper" />
      </PageHeader>

      {!token || (refused && !overview) ? (
        <section aria-label="Owner token" className="flex max-w-xl flex-col gap-3 rounded-[4px] border border-line bg-card p-5">
          <h2 className="text-base font-medium">Owner token</h2>
          <p className="text-sm text-muted">The chat is for the brain's owner. The token stays in this tab only.</p>
          {refused && <Badge health="critical" label={refused} />}
          <form onSubmit={signIn} className="flex flex-col gap-2 sm:flex-row">
            <input
              type="password"
              autoComplete="off"
              aria-label="Owner token"
              value={draftToken}
              onChange={(e) => setDraftToken(e.target.value)}
              className={`${input} font-mono`}
              placeholder="MB_OWNER_TOKEN"
            />
            <button type="submit" className={primary} disabled={!draftToken.trim()}>
              Open the chat
            </button>
          </form>
        </section>
      ) : !overview && failed ? (
        <section className="flex max-w-xl flex-col gap-2 rounded-[4px] border border-line bg-card p-5">
          <Notice state="error">Can't open the chat: {plainError(failed)}.</Notice>
          <button type="button" className={`${plain} self-start`} onClick={loadOverview}>
            Try again
          </button>
        </section>
      ) : !overview ? (
        <Notice state="loading">Loading…</Notice>
      ) : (
        <div className="grid min-w-0 gap-6 lg:grid-cols-[300px_minmax(0,1fr)]">
          <Sidebar overview={overview} selected={selected} onSelect={setSelected} scope={scope} setScope={setScope} />
          <Conversation
            key={selected ?? 'new'}
            token={token}
            id={selected}
            newScope={scope}
            configured={overview.configured}
            notes={notes}
            setNote={setNote}
            onCreated={(id) => {
              setSelected(id)
              loadOverview()
            }}
            onTurnDone={loadOverview}
          />
        </div>
      )}
    </>
  )
}

function SpendMeter({ spend }: { spend: Spend }) {
  return (
    <div className="flex flex-col gap-1.5" data-k="spend">
      <div className="flex items-baseline justify-between gap-3 text-sm">
        <span className="text-muted">Spent today</span>
        <span className="num font-mono">
          {dollars(spend.today_usd)} of {dollars(spend.cap_usd)}
        </span>
      </div>
      <Meter value={spend.today_usd} max={Math.max(spend.cap_usd, 0.0001)} label="Chat spend today against the daily cap" />
      <span className="text-xs text-muted">The daily cap resets at 00:00 UTC; the owner sets it in the brain's settings.</span>
    </div>
  )
}

function Sidebar({
  overview,
  selected,
  onSelect,
  scope,
  setScope,
}: {
  overview: Overview
  selected: number | null
  onSelect: (id: number | null) => void
  scope: Scope
  setScope: (s: Scope) => void
}) {
  return (
    <section aria-label="Conversations" className="flex min-w-0 flex-col gap-4 rounded-[4px] border border-line bg-card p-4 lg:self-start">
      <SpendMeter spend={overview.spend} />
      {!overview.configured && <Badge health="warning" label="Not set up: the brain has no Anthropic API key" />}
      <div className="flex flex-col gap-2">
        <span className="text-sm text-muted">New conversation can</span>
        <div className="grid grid-cols-3 rounded-[3px] border border-line text-sm" role="radiogroup" aria-label="What the assistant may do">
          {SCOPES.map((s) => (
            <button
              key={s.scope}
              type="button"
              role="radio"
              aria-checked={scope === s.scope}
              title={s.about}
              onClick={() => {
                setScope(s.scope)
                onSelect(null)
              }}
              className={`px-2 py-1.5 transition-colors ${scope === s.scope ? 'bg-ink text-bg' : 'text-muted hover:text-ink'}`}
            >
              {s.label}
            </button>
          ))}
        </div>
        <span className="text-xs text-muted">{SCOPES.find((s) => s.scope === scope)?.about}.</span>
        <button type="button" className={plain} onClick={() => onSelect(null)} aria-pressed={selected == null}>
          New conversation
        </button>
      </div>
      <h2 className="text-sm font-medium">Earlier</h2>
      {overview.conversations.length === 0 ? (
        <Notice state="empty" className="py-0">
          No conversations yet. Write a message to start one; it is kept here with every tool call it made.
        </Notice>
      ) : (
        <ul className="-mx-1 flex max-h-56 flex-col overflow-y-auto lg:max-h-[60vh]" data-k="conversations">
          {overview.conversations.map((c) => (
            <li key={c.id}>
              <button
                type="button"
                onClick={() => onSelect(c.id)}
                aria-current={selected === c.id ? 'true' : undefined}
                className={`flex w-full min-w-0 flex-col items-start gap-0.5 rounded-[3px] px-2 py-1.5 text-left text-sm ${selected === c.id ? 'bg-surface' : 'hover:bg-surface'}`}
              >
                <span className="w-full truncate">{c.title || 'Untitled'}</span>
                <span className="text-xs text-muted">
                  {SCOPES.find((s) => s.scope === c.scope)?.label} · {when(new Date(c.updated_at))} · <span className="num font-mono">{dollars(c.cost_usd)}</span>
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </section>
  )
}

function Conversation({
  token,
  id,
  newScope,
  configured,
  notes,
  setNote,
  onCreated,
  onTurnDone,
}: {
  token: string
  id: number | null
  newScope: Scope
  configured: boolean
  notes: Record<number, Note>
  setNote: (cid: number, note: Note | null) => void
  onCreated: (id: number) => void
  onTurnDone: () => void
}) {
  const [view, setView] = useState<ConversationView | null>(null)
  const [items, setItems] = useState<Item[]>([])
  const [text, setText] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const abort = useRef<AbortController | null>(null)
  const convId = useRef<number | null>(id)
  // The conversation this view writes to (a new one once created), for its note.
  const [cid, setCid] = useState<number | null>(id)
  const note = cid != null ? notes[cid] : undefined
  const mounted = useRef(true)
  const end = useRef<HTMLDivElement | null>(null)

  const load = useCallback(
    (cid: number) =>
      chatApi.conversation(token, cid).then(
        (v) => {
          setView(v)
          setItems(historyItems(v.messages))
        },
        (e: unknown) => setError(e instanceof Error ? e.message : String(e)),
      ),
    [token],
  )

  useEffect(() => {
    if (id != null) load(id)
    return () => abort.current?.abort()
  }, [id, load])

  useEffect(() => {
    mounted.current = true
    return () => {
      mounted.current = false
    }
  }, [])

  useEffect(() => {
    end.current?.scrollIntoView?.({ block: 'nearest' })
  }, [items, note])

  const send = async (message: string) => {
    setError(null)
    setBusy(true)
    const ctl = new AbortController()
    abort.current = ctl
    let cid = convId.current
    try {
      if (cid == null) {
        cid = (await chatApi.create(token, newScope)).conversation.id
        convId.current = cid
        setCid(cid)
      }
      const turn = cid
      setNote(turn, null)
      setItems((xs) => [...xs, { kind: 'user', text: message }])
      // An error or an early stop goes to the conversation's note, which
      // outlives the reload of the stored history below.
      await chatApi.send(
        token,
        turn,
        message,
        (e) => {
          const n = turnNote(e)
          if (n) setNote(turn, n)
          else setItems((xs) => applyEvent(xs, e))
        },
        ctl.signal,
      )
    } catch (e) {
      const stopped = ctl.signal.aborted
      const text = e instanceof Error ? e.message : String(e)
      if (cid == null) {
        // The conversation was never made.
        if (!stopped) setError(text)
      } else setNote(cid, stopped ? { kind: 'note', tone: 'muted', text: 'Stopped.' } : { kind: 'note', tone: 'error', text })
    } finally {
      setBusy(false)
      abort.current = null
    }
    if (cid == null) return
    if (!mounted.current) {
      // The owner moved to another conversation mid-turn: just refresh the list.
      onTurnDone()
    } else if (id == null) {
      // The new conversation takes the selection (this view remounts), even
      // when its first turn was stopped or failed, so "New conversation" or
      // another scope then starts a new one.
      onCreated(cid)
    } else {
      await load(cid)
      onTurnDone()
    }
  }

  const submit = (e?: FormEvent) => {
    e?.preventDefault()
    const m = text.trim()
    if (!m || busy) return
    setText('')
    void send(m)
  }

  const onKey = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) {
      e.preventDefault()
      submit()
    }
  }

  const c = view?.conversation
  const scope = c?.scope ?? newScope
  return (
    <section aria-label="Conversation" className="flex min-w-0 flex-col gap-4 rounded-[4px] border border-line bg-card p-4 sm:p-5">
      <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
        <h2 className="min-w-0 truncate text-base font-medium">{c ? c.title || 'Untitled' : 'New conversation'}</h2>
        <span className="text-xs text-muted" data-k="scope">
          Can: {SCOPES.find((s) => s.scope === scope)?.about.toLowerCase()}
          {c && (
            <>
              {' '}
              · {modelName(c.model)} · <span className="num font-mono">{dollars(c.cost_usd)}</span>
            </>
          )}
        </span>
      </div>

      <ol className="flex min-w-0 flex-col gap-3" data-k="messages" aria-live="polite">
        {items.length === 0 && !busy && !note && (
          <li className="text-sm text-muted">
            Ask about the agenda, a pool, a memo or a policy. The assistant looks things up with the brain's own tools and shows each call it makes.
          </li>
        )}
        {items.map((it, i) => (
          <Row key={i} it={it} />
        ))}
        {note && <Row it={note} />}
        {busy && (
          <li className="text-sm text-muted" data-k="working">
            Working…
          </li>
        )}
      </ol>
      <div ref={end} />

      {error && <Badge health="critical" label={error} />}
      {view && <LinksLine links={view.links} />}

      <form onSubmit={submit} className="flex flex-col gap-2">
        <textarea
          aria-label="Message"
          rows={3}
          value={text}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={onKey}
          disabled={!configured}
          placeholder={configured ? 'Message the brain (Enter sends, Shift+Enter for a new line)' : 'The chat needs an Anthropic API key on the brain'}
          className={`${input} resize-y`}
        />
        <div className="flex items-center justify-end gap-2">
          {busy ? (
            <button type="button" className={plain} onClick={() => abort.current?.abort()}>
              Stop
            </button>
          ) : null}
          <button type="submit" className={primary} disabled={busy || !configured || !text.trim()}>
            Send
          </button>
        </div>
      </form>
      <Attribution sources={['brain', 'coingecko']} />
    </section>
  )
}

function Row({ it }: { it: Item }) {
  switch (it.kind) {
    case 'user':
      return (
        <li className="ml-auto max-w-[85%] whitespace-pre-wrap rounded-[4px] bg-surface px-3 py-2 text-sm" data-k="user">
          {it.text}
        </li>
      )
    case 'assistant':
      return (
        <li className="whitespace-pre-wrap text-sm leading-relaxed" data-k="assistant">
          {it.text}
        </li>
      )
    case 'thinking':
      return (
        <li className="whitespace-pre-wrap border-l-2 border-line pl-3 text-xs text-muted" data-k="thinking">
          {it.text}
        </li>
      )
    case 'note':
      return (
        <li data-k="note">
          <Badge health={it.tone === 'error' ? 'critical' : 'warning'} label={it.text} />
        </li>
      )
    case 'tool':
      return <ToolRow it={it} />
  }
}

function ToolRow({ it }: { it: Extract<Item, { kind: 'tool' }> }) {
  const r = it.result
  const state = r == null ? 'running' : r.ok ? 'ok' : 'refused'
  return (
    <li data-k="tool" data-state={state}>
      <details className="rounded-[3px] border border-line text-sm">
        <summary className="flex cursor-pointer list-none items-center gap-2 px-2.5 py-1.5">
          <svg viewBox="0 0 16 16" className="h-3.5 w-3.5 shrink-0" fill="none" stroke={`var(--st-${state === 'ok' ? 'good' : state === 'running' ? 'warning' : 'critical'})`} strokeWidth="2" strokeLinecap="round" aria-hidden="true">
            {state === 'ok' ? <path d="M3.5 8.5l3 3 6-7" /> : state === 'running' ? <path d="M8 3v5l3 2" /> : <path d="M4.5 4.5l7 7M11.5 4.5l-7 7" />}
          </svg>
          <span className="font-mono text-xs font-medium">{it.name}</span>
          <span className="min-w-0 flex-1 truncate font-mono text-xs text-muted" data-k="args">
            {argsLine(it.name, it.input)}
          </span>
          <span className={`max-w-[45%] shrink-0 truncate text-xs ${state === 'refused' ? 'text-ink' : 'text-muted'}`} data-k="summary">
            {r == null ? 'Running…' : r.summary}
          </span>
        </summary>
        <div className="flex min-w-0 flex-col gap-2 border-t border-line px-2.5 py-2">
          <span className="text-xs text-muted">Arguments</span>
          <pre className="scroll-x max-h-60 overflow-auto rounded-[3px] bg-surface p-2 font-mono text-xs">{JSON.stringify(it.input, null, 2)}</pre>
          {r && (
            <>
              <span className="text-xs text-muted">{r.ok ? 'Result' : 'Refused'}</span>
              <pre className="scroll-x max-h-80 overflow-auto rounded-[3px] bg-surface p-2 font-mono text-xs" data-k="result">
                {r.json != null ? JSON.stringify(r.json, null, 2) : r.content}
              </pre>
            </>
          )}
        </div>
      </details>
    </li>
  )
}

function LinksLine({ links }: { links: Links }) {
  const parts = [
    ...links.memos.map((m) => (
      <a key={`m${m.id}`} href={`#/memo/${m.id}`}>
        memo {m.id}
      </a>
    )),
    ...links.proposals.map((p) => (
      <a key={`p${p.id}`} href={`#/opportunities/${encodeURIComponent(p.policy)}`}>
        proposal {p.policy}
      </a>
    )),
    ...links.agenda.map((a) => (
      <a key={`a${a.id}`} href="#/agenda">
        agenda item {a.id}
      </a>
    )),
    ...links.claims.map((c) => <span key={`c${c.id}`}>claim {c.id}</span>),
  ]
  if (!parts.length) return null
  return (
    <p className="text-xs text-muted" data-k="links">
      From this conversation:{' '}
      {parts.map((p, i) => (
        <span key={i}>
          {i > 0 && ', '}
          {p}
        </span>
      ))}
    </p>
  )
}
