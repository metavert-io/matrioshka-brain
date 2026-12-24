// The owner's page for what the site puts outside it (#/owner/shares): the
// answers holders shared (each wallet shortened), the live alerts with every
// post made to Telegram and X, and each channel's state and caps; any of them
// taken down with a styled confirm (a post is deleted where the channel
// allows it; an alert whose posts weren't all deleted can be taken down
// again, and each post that may still be up has its own Delete). Whether
// posting is on at all is said above the channels. The owner token is kept for this tab only and sent as a Bearer
// header, never a cookie. Everything here is someone else's text or the
// brain's words, drawn as React text.
import { useCallback, useEffect, useState } from 'react'
import { Notice, PageHeader } from '../../components/ui'
import { OWNER_TOKEN_KEY } from '../developers/developers'
import { Section } from '../developers/parts'
import { Modal } from '../Modal'
import { input, plain, primary } from '../ui'
import OwnerGo from '../go/OwnerGo'
import { ShareError, agoShort, botWords, channelName, oneLine, postMayBeUp, postingNote, shareApi, takedownUnfinished, takedownWords, type OwnerAlert, type OwnerAlerts, type Post, type ShareSummary } from './share'

function readToken(): string {
  try {
    return sessionStorage.getItem(OWNER_TOKEN_KEY) ?? ''
  } catch {
    return ''
  }
}

type Target = { kind: 'share'; s: ShareSummary } | { kind: 'alert'; a: OwnerAlert } | { kind: 'post'; p: Post }

export default function OwnerShares() {
  const [token, setToken] = useState(readToken)
  const [v, setV] = useState('')
  const [shares, setShares] = useState<ShareSummary[] | null>(null)
  const [alerts, setAlerts] = useState<OwnerAlerts | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [refused, setRefused] = useState(false)
  const [target, setTarget] = useState<Target | null>(null)
  const [busy, setBusy] = useState(false)
  const [done, setDone] = useState<string | null>(null)
  const [now, setNow] = useState(() => Date.now())

  const load = useCallback(async () => {
    if (!token) return
    try {
      const [s, a] = await Promise.all([shareApi.owner.shares(token), shareApi.owner.alerts(token, 7)])
      setShares(s.shares ?? [])
      setNow(Date.now())
      setAlerts(a)
      setError(null)
      setRefused(false)
    } catch (e) {
      if (e instanceof ShareError && e.status === 403) setRefused(true)
      else setError(e instanceof ShareError ? e.message : 'The brain didn’t answer; it may be restarting.')
    }
  }, [token])
  useEffect(() => {
    const t = setTimeout(() => void load(), 0)
    return () => clearTimeout(t)
  }, [load])

  const save = (t: string) => {
    try {
      sessionStorage.setItem(OWNER_TOKEN_KEY, t)
    } catch {
      // Storage off: the token lasts until the page closes.
    }
    setToken(t)
  }

  const takeDown = async () => {
    if (!target) return
    setBusy(true)
    try {
      if (target.kind === 'share') {
        await shareApi.owner.removeShare(token, target.s.id)
        setDone('The shared answer is taken down: its page and picture are gone.')
      } else if (target.kind === 'alert') {
        setDone(takedownWords(await shareApi.owner.removeAlert(token, target.a.id)))
      } else {
        const r = await shareApi.owner.removePost(token, target.p.id)
        setDone(takedownWords({ ...r, channel: target.p.channel }))
      }
      setTarget(null)
      await load()
    } catch (e) {
      setDone(e instanceof ShareError ? e.message : 'The brain didn’t answer; try again in a minute.')
      setTarget(null)
    } finally {
      setBusy(false)
    }
  }

  return (
    <div data-testid="owner-shares" className="flex flex-col gap-6">
      <PageHeader title="Shares and alerts" note="What the site puts outside itself: answers holders shared, the live alerts, and every post to Telegram and X. Take any of them down. Owner only." />
      {!token || refused ? (
        <Section title="Owner only">
          <form
            data-testid="owner-token-form"
            className="flex flex-wrap items-end gap-2"
            onSubmit={(e) => {
              e.preventDefault()
              if (v.trim()) save(v.trim())
            }}
          >
            <label className="flex min-w-0 flex-1 flex-col gap-1 text-sm">
              <span className="text-muted">{refused ? 'The owner token was not accepted. Try again:' : 'Enter the owner token to see the shares and alerts. It’s kept for this tab only.'}</span>
              <input type="password" autoComplete="off" value={v} onChange={(e) => setV(e.target.value)} className={`${input} font-mono`} placeholder="MB_OWNER_TOKEN" aria-label="Owner token" />
            </label>
            <button type="submit" className={primary} disabled={!v.trim()}>
              Show
            </button>
          </form>
        </Section>
      ) : error ? (
        <Section title="Shares and alerts">
          <Notice state="error">{error}</Notice>
        </Section>
      ) : !shares || !alerts ? (
        <div data-state="loading" aria-label="Loading" className="h-48 rounded-[4px] bg-surface" />
      ) : (
        <>
          {done && (
            <p role="status" data-testid="owner-shares-done" className="rounded-[3px] border-l-2 bg-surface px-3 py-2 text-sm" style={{ borderColor: 'var(--st-good)' }}>
              {done}
            </p>
          )}
          <Section title="Channels" note="Every try counts against a channel’s caps.">
            <p data-testid="owner-posting" data-on={alerts.posting?.on === true ? 'yes' : 'no'} className={`text-sm ${alerts.posting?.on === true ? '' : 'font-medium'}`}>
              {postingNote(alerts.posting)}
            </p>
            {(() => {
              const bw = botWords(alerts.bot)
              if (!bw) return null
              return (
                <p data-testid="owner-bot" data-flag={bw.flag ? 'yes' : 'no'} className="text-sm">
                  {bw.line}
                  {bw.flag && (
                    <span className="block font-medium" style={{ color: 'var(--st-critical)' }}>
                      {bw.flag}
                    </span>
                  )}
                </p>
              )
            })()}
            <ul data-testid="owner-channels" className="flex flex-col gap-1 text-sm">
              {alerts.channels.map((c) => (
                <li key={c.name} data-channel={c.name} className="flex flex-wrap gap-x-3">
                  <span className="w-20 font-medium">{channelName(c.name)}</span>
                  <span className={c.state === 'on' ? '' : 'text-muted'}>{oneLine(c.state, 120)}</span>
                  <span className="text-muted tabular-nums">
                    {c.last_hour} of {c.per_hour} this hour · {c.today} of {c.per_day} today
                  </span>
                </li>
              ))}
            </ul>
          </Section>
          <Section title="Live alerts, last 7 days">
            {alerts.alerts.length === 0 ? (
              <Notice state="empty">No alerts yet. One shows when a pool loses 80% or more of its SOL within 5 minutes, from 50 SOL or more.</Notice>
            ) : (
              <ul data-testid="owner-alerts" className="flex flex-col divide-y divide-line">
                {alerts.alerts.map((a) => (
                  <li key={a.id} data-alert={a.id} className="flex flex-col gap-1 py-2 text-sm">
                    <div className="flex flex-wrap items-baseline gap-x-3">
                      <span className="w-20 shrink-0 text-muted tabular-nums">{agoShort(a.at, now)}</span>
                      <span className={`min-w-0 flex-1 ${a.removed_at ? 'text-muted line-through' : ''}`}>{a.words}</span>
                      {a.removed_at ? (
                        <>
                          <span className="text-xs text-muted">taken down</span>
                          {takedownUnfinished(a) && (
                            <button type="button" className={`${plain} px-2 py-0.5 text-xs`} onClick={() => setTarget({ kind: 'alert', a })} data-k="owner-alert-retry">
                              Take down again
                            </button>
                          )}
                        </>
                      ) : (
                        <button type="button" className={`${plain} px-2 py-0.5 text-xs`} onClick={() => setTarget({ kind: 'alert', a })} data-k="owner-alert-remove">
                          Take down
                        </button>
                      )}
                    </div>
                    {a.posts.map((p) => (
                      <PostLine key={p.id} p={p} onRemove={(p) => setTarget({ kind: 'post', p })} />
                    ))}
                  </li>
                ))}
              </ul>
            )}
          </Section>
          <BriefPosts posts={alerts.posts.filter((p) => p.kind === 'brief')} now={now} onRemove={(p) => setTarget({ kind: 'post', p })} />
          <BriefPosts title="Demo bot posts" posts={alerts.posts.filter((p) => p.kind === 'demo')} now={now} onRemove={(p) => setTarget({ kind: 'post', p })} />
          <OwnerGo token={token} />
          <Section title="Shared answers" note="Newest first; the sharer’s wallet is shortened.">
            {shares.length === 0 ? (
              <Notice state="empty">No answers shared yet.</Notice>
            ) : (
              <ul data-testid="owner-share-list" className="flex flex-col divide-y divide-line">
                {shares.map((s) => (
                  <li key={s.id} data-share={s.id} className="flex flex-wrap items-baseline gap-x-3 gap-y-1 py-2 text-sm">
                    <span className="w-20 shrink-0 text-muted tabular-nums">{agoShort(s.created_at, now)}</span>
                    <a href={s.url} target="_blank" rel="noopener" className="min-w-0 flex-1 truncate">
                      {s.question || 'A shared answer'}
                    </a>
                    <span className="num font-mono text-xs text-muted">{s.wallet}</span>
                    <button type="button" className={`${plain} px-2 py-0.5 text-xs`} onClick={() => setTarget({ kind: 'share', s })} data-k="owner-share-remove">
                      Take down
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </Section>
        </>
      )}
      <Modal open={!!target} title={target?.kind === 'share' ? 'Take this shared answer down?' : target?.kind === 'alert' ? 'Take this alert down?' : 'Delete this post?'} onClose={() => setTarget(null)}>
        <p className="text-sm">
          {target?.kind === 'share'
            ? 'Its page and picture stop working for everyone at once.'
            : target?.kind === 'alert'
              ? 'It leaves the Brain Cam, and each of its posts is deleted where the channel allows it.'
              : 'The post is deleted where the channel allows it.'}
        </p>
        <div className="flex flex-wrap justify-end gap-2">
          <button type="button" className={plain} onClick={() => setTarget(null)}>
            Cancel
          </button>
          <button type="button" className={primary} disabled={busy} onClick={() => void takeDown()} data-k="owner-confirm">
            {busy ? 'Taking it down…' : 'Take it down'}
          </button>
        </div>
      </Modal>
    </div>
  )
}

function PostLine({ p, onRemove }: { p: Post; onRemove: (p: Post) => void }) {
  return (
    <div data-post={p.id} className="flex flex-wrap items-baseline gap-x-3 pl-[5.75rem] text-xs text-muted">
      <span className="min-w-0 flex-1">
        {channelName(p.channel)}: {p.state === 'sent' ? 'posted' : p.state === 'removed' ? 'deleted' : p.state === 'remove_failed' ? 'couldn’t be deleted' : p.state === 'sending' ? 'being sent' : p.state}
        {p.error && ` (${oneLine(p.error, 240)})`}
      </span>
      {postMayBeUp(p) && (
        <button type="button" className={`${plain} px-2 py-0.5 text-xs`} onClick={() => onRemove(p)} aria-label={`Delete the ${channelName(p.channel)} post`} data-k="owner-post-remove">
          Delete
        </button>
      )}
    </div>
  )
}

function BriefPosts({ posts, now, onRemove, title = 'Brain Brief posts' }: { posts: Post[]; now: number; onRemove: (p: Post) => void; title?: string }) {
  if (posts.length === 0) return null
  return (
    <Section title={title}>
      <ul className="flex flex-col divide-y divide-line">
        {posts.map((p) => (
          <li key={p.id} data-post={p.id} className="flex flex-wrap items-baseline gap-x-3 py-2 text-sm">
            <span className="w-24 shrink-0 tabular-nums">{p.kind === 'brief' ? oneLine(p.ref, 12) : agoShort(p.at, now)}</span>
            {p.kind !== 'brief' && <span className="min-w-0 flex-1 truncate">{oneLine(p.text, 120)}</span>}
            <span className="min-w-0 flex-1 text-muted">
              {channelName(p.channel)}: {p.state}
              {p.error && ` (${oneLine(p.error, 120)})`}
            </span>
            {p.state !== 'removed' && (
              <button type="button" className={`${plain} px-2 py-0.5 text-xs`} onClick={() => onRemove(p)} data-k="owner-post-remove">
                Delete
              </button>
            )}
          </li>
        ))}
      </ul>
    </Section>
  )
}
