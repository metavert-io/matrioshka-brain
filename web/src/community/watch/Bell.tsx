// The header's bell: a signed-in wallet's
// watchlist alerts, read while a page of the site is open (every minute, not
// while the tab is hidden; no browser notifications). Hidden for a visitor
// who isn't signed in. Opening it shows the newest alerts and marks them
// read; the whole inbox and the watchlist are at #/watch. Signed out anywhere
// (another tab too), it goes at once; signed in, it reads again.
import { useCallback, useEffect, useId, useRef, useState } from 'react'
import { useOnSessionChange, useRequests } from '../sessionHooks'
import { agoShort, badge, kindWords, watchApi, type Inbox } from './watch'

const EVERY_MS = 60_000

export function Bell() {
  const [inbox, setInbox] = useState<Inbox | null>(null)
  const [open, setOpen] = useState(false)
  const [now, setNow] = useState(() => Date.now())
  const box = useRef<HTMLDivElement>(null)
  const button = useRef<HTMLButtonElement>(null)
  const id = useId()
  const reqs = useRequests()
  const load = useCallback(async () => {
    if (typeof document !== 'undefined' && document.hidden) return
    // A read from before a later one, or from before the session changed, is dropped.
    const r = reqs.start()
    try {
      const v = await watchApi.inbox(8)
      if (r.fresh()) setInbox(v)
    } catch {
      // Unreachable: the bell keeps what it showed.
    }
    setNow(Date.now())
  }, [reqs])
  // Signed in, out or as another wallet anywhere (another tab too): the last wallet's alerts go at once, then it
  // reads again.
  useOnSessionChange(() => {
    setInbox(null)
    setOpen(false)
    void load()
  })
  useEffect(() => {
    const first = setTimeout(() => void load(), 0)
    const t = setInterval(() => void load(), EVERY_MS)
    const again = () => void load()
    addEventListener('focus', again)
    addEventListener('mb-watch-changed', again)
    return () => {
      clearTimeout(first)
      clearInterval(t)
      removeEventListener('focus', again)
      removeEventListener('mb-watch-changed', again)
    }
  }, [load])
  useEffect(() => {
    if (!open) return
    const away = (e: PointerEvent) => {
      if (box.current && !box.current.contains(e.target as Node)) setOpen(false)
    }
    const page = () => setOpen(false)
    document.addEventListener('pointerdown', away)
    addEventListener('hashchange', page)
    return () => {
      document.removeEventListener('pointerdown', away)
      removeEventListener('hashchange', page)
    }
  }, [open])
  if (!inbox) return null
  const count = badge(inbox.unread)
  const toggle = () => {
    const next = !open
    setOpen(next)
    if (next && inbox.unread > 0 && inbox.latest != null) {
      const upto = inbox.latest
      void watchApi.read(upto).then(
        () => setInbox((x) => (x ? { ...x, unread: 0, alerts: x.alerts.map((a) => ({ ...a, read: a.read || a.id <= upto })) } : x)),
        () => {},
      )
    }
  }
  return (
    <div
      ref={box}
      className="relative"
      onKeyDown={(e) => {
        if (e.key === 'Escape' && open) {
          e.stopPropagation()
          setOpen(false)
          button.current?.focus()
        }
      }}
    >
      <button
        ref={button}
        type="button"
        data-testid="watch-bell"
        aria-expanded={open}
        aria-controls={id}
        aria-label={count ? `Watchlist alerts: ${inbox.unread} unread` : 'Watchlist alerts'}
        title="Watchlist alerts"
        onClick={toggle}
        className="relative inline-flex size-8 cursor-pointer items-center justify-center rounded-full border border-line text-ink hover:bg-surface"
      >
        <svg viewBox="0 0 16 16" className="h-4 w-4" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <path d="M4 6.5a4 4 0 0 1 8 0c0 3 1.2 4.3 1.5 4.8H2.5C2.8 10.8 4 9.5 4 6.5z" />
          <path d="M6.5 13.2a1.6 1.6 0 0 0 3 0" />
        </svg>
        {count && (
          <span data-testid="watch-bell-count" className="absolute -top-1 -right-1 min-w-4 rounded-full px-1 text-center text-[10px] leading-4 font-medium tabular-nums" style={{ background: 'var(--st-critical)', color: '#fff' }}>
            {count}
          </span>
        )}
      </button>
      {open && (
        <div id={id} data-testid="watch-bell-panel" role="region" aria-label="Watchlist alerts" className="absolute top-full right-0 z-40 mt-2 flex w-[min(24rem,calc(100vw-2rem))] flex-col gap-2 rounded-[4px] border border-line bg-card p-3 text-sm text-ink shadow-xl">
          <div className="flex items-baseline justify-between gap-2">
            <p className="font-medium">Watchlist alerts</p>
            <a href="#/watch" className="text-xs">
              Your watchlist ›
            </a>
          </div>
          {inbox.alerts.length === 0 ? (
            <p className="text-muted">No alerts yet. Add coins to your watchlist and the brain tells you here when their pools drain or their largest holders move tokens.</p>
          ) : (
            <ul className="flex max-h-[60vh] flex-col divide-y divide-line overflow-y-auto">
              {inbox.alerts.map((a) => (
                <li key={a.id} data-alert={a.id} className="flex flex-col gap-0.5 py-2">
                  <span className="flex items-baseline justify-between gap-2 text-xs text-muted">
                    <span>
                      {!a.read && <span className="mr-1 inline-block size-1.5 rounded-full align-middle" style={{ background: 'var(--st-critical)' }} aria-label="new" />}
                      {kindWords(a.kind)}
                    </span>
                    <span className="tabular-nums">{agoShort(a.at, now)}</span>
                  </span>
                  <a href={a.links.check} className="text-ink no-underline hover:underline">
                    {a.words}
                  </a>
                </li>
              ))}
            </ul>
          )}
          <p className="text-xs text-muted">Facts from Solana, not advice.</p>
        </div>
      )}
    </div>
  )
}
