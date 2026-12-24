// The signed-in session, one copy for the whole site. Signing out on the
// Holders page used to leave the header's wallet chip, Ask, the bell and the
// other holder surfaces acting signed in (12-21): each kept its own copy of
// who was signed in (the chip didn't follow the session at all, only a
// connected wallet), and nothing told the others. Now this store says who is
// signed in, as this tab last learned it, and every surface follows it
// (sessionHooks.ts is the React side). It changes when:
// - this tab signs in (siws.ts) or out (sessionHooks.ts's signOutEverywhere);
// - another tab does (a BroadcastChannel, else a storage event);
// - a read finds out (GET /api/community/me: on load, when the tab comes
//   back, the Holders page's own reads);
// - a holder route answers 401 (watchFetch: the session expired or was
//   revoked on the server).
// `epoch` moves on every change after the first read, so a surface holding
// holder data reads again (and drops what belonged to the last wallet: a
// change from one wallet to another counts as a sign-out and a sign-in).
// Every change of state that moves the epoch also moves the generation that
// request tickets carry (the first read only learns what already was, so a
// 401 to a request from before it still counts; review F7): an answer to a
// request that started before the latest change is ignored, and among answers from the same generation only
// one newer than the last one heard counts, so a slow or out-of-order answer
// can't undo a sign-in, a sign-out or an expiry. Pure apart from what it is
// handed (no network, no React), so node:test covers it (session.test.ts).

export type SessionStatus = 'unknown' | 'in' | 'out'
export type SessionState = { status: SessionStatus; wallet: string | null; epoch: number }
/** Between tabs: a sign-in, or a sign-out by the holder ('user': the other tabs disconnect that wallet too) or by the
 * brain ('server': the session ended; the wallet stays connected, so signing in again is one click). */
export type SessionMessage = { kind: 'in'; wallet: string } | { kind: 'out'; by: 'user' | 'server' }
/** Taken when a request starts: the generation then, and the request's place in line. */
export type Ticket = { gen: number; n: number }

export const SESSION_CHANNEL = 'mb.session'

export type Session = ReturnType<typeof createSession>

export function createSession() {
  let state: SessionState = { status: 'unknown', wallet: null, epoch: 0 }
  /** Moves on every change of state: answers to requests from before it are stale. */
  let gen = 0
  /** Requests numbered as they start, and the newest one whose answer was heard. */
  let issued = 0
  let heard = 0
  const listeners = new Set<() => void>()
  const outs = new Set<(wallet: string | null) => void>()
  let post: ((m: SessionMessage) => void) | null = null

  /** A read only sets what was unknown; anything else that changes it moves the epoch. Returns whether it changed. */
  const set = (status: SessionStatus, wallet: string | null, read: boolean) => {
    if (state.status === status && state.wallet === wallet) return false
    const bump = !(read && state.status === 'unknown')
    if (bump) gen++
    state = { status, wallet, epoch: state.epoch + (bump ? 1 : 0) }
    for (const f of [...listeners]) f()
    return true
  }
  /** Whether an answer to the request `t` may still change anything (and, if so, it is the newest heard). */
  const current = (t: Ticket) => {
    if (t.gen !== gen || t.n <= heard) return false
    heard = t.n
    return true
  }

  return {
    now: (): SessionState => state,
    subscribe(f: () => void): () => void {
      listeners.add(f)
      return () => listeners.delete(f)
    },
    /** Taken when a request starts; handed back with its answer. */
    ticket: (): Ticket => ({ gen, n: ++issued }),
    /** What a read found: the signed-in wallet, or null for nobody. */
    read(wallet: string | null, t: Ticket) {
      if (!current(t)) return
      set(wallet ? 'in' : 'out', wallet, true)
    },
    /** A holder route refused a request (401): the session is gone. The other tabs are told when it had been signed in. */
    refused(t: Ticket) {
      if (state.status === 'out' || !current(t)) return
      const was = state.status
      set('out', null, true)
      if (was === 'in') post?.({ kind: 'out', by: 'server' })
    },
    /** This tab signed in as `wallet`. */
    signedIn(wallet: string) {
      if (!set('in', wallet, false)) gen++
      post?.({ kind: 'in', wallet })
    },
    /** This tab signed out (the brain said so). */
    signedOut() {
      if (!set('out', null, false)) gen++
      post?.({ kind: 'out', by: 'user' })
    },
    /** Another tab's message (anything else is ignored). */
    receive(m: unknown) {
      const v = m as Partial<SessionMessage & { wallet: unknown; by: unknown }> | null
      if (v?.kind === 'in' && typeof v.wallet === 'string' && v.wallet) {
        if (!set('in', v.wallet, false)) gen++
      } else if (v?.kind === 'out') {
        const was = state.wallet
        if (!set('out', null, false)) gen++
        if (v.by === 'user') for (const f of [...outs]) f(was)
      }
    },
    /** Called with the wallet that was signed in here when the holder signed out in another tab (it disconnects here too). */
    onSignedOutElsewhere(f: (wallet: string | null) => void): () => void {
      outs.add(f)
      return () => outs.delete(f)
    },
    /** Where this tab's own changes go (the other tabs). */
    connect(p: ((m: SessionMessage) => void) | null) {
      post = p
    },
  }
}

/** For a request a surface makes for the signed-in wallet (a link code, a new key): call when it starts; its answer
 * may be shown only while the result is true (no sign-in, sign-out or other wallet since; review F4). */
export function sameSession(s: Pick<Session, 'now'>): () => boolean {
  const at = s.now().epoch
  return () => s.now().epoch === at
}

/** `p`, or a failure after `ms` (it may still settle later; its ticket decides whether it counts then). */
export function withTimeout<T>(p: Promise<T>, ms: number): Promise<T> {
  return new Promise<T>((ok, no) => {
    const t = setTimeout(() => no(new Error('timed out')), ms)
    p.then(
      (v) => {
        clearTimeout(t)
        ok(v)
      },
      (e) => {
        clearTimeout(t)
        no(e)
      },
    )
  })
}

/** What the Holders page may show of its last GET /me read: nothing (null) once signed out, nothing yet (undefined)
 * while the session is another wallet's than the read's, else the read. */
export function meFor<M extends { wallet: string }>(s: Pick<SessionState, 'status' | 'wallet'>, me: M | null | undefined): M | null | undefined {
  if (s.status === 'out') return null
  if (s.status === 'in' && me && me.wallet !== s.wallet) return undefined
  return me
}

/** For a surface's own reads: `start()` when one begins; its answer counts only while `fresh()` (no later read of this
 * surface began and the session hasn't changed since). A surface reads again on every change (useOnSessionChange), so
 * an answer dropped here always has a newer one coming. */
export function requests(s: Pick<Session, 'now'>) {
  let n = 0
  return {
    start() {
      const mine = ++n
      const epoch = s.now().epoch
      return { fresh: () => mine === n && s.now().epoch === epoch }
    },
  }
}

/** The site's session. */
export const session = createSession()

type HeadersLike = Headers | [string, string][] | Record<string, string> | undefined
const hasAuthorization = (h: HeadersLike) =>
  !h ? false : typeof (h as Headers).has === 'function' ? (h as Headers).has('authorization') : Array.isArray(h) ? h.some(([k]) => k.toLowerCase() === 'authorization') : Object.keys(h).some((k) => k.toLowerCase() === 'authorization')

/** Whether a 401 from this request means the holder's session is gone: a call to this site's /api/community/ that
 * sent the session cookie, apart from signing in (nonce, login) and the owner's pages (an owner token, not a session). */
export function holderRoute(url: string, origin: string, init: { credentials?: string; headers?: HeadersLike } = {}): boolean {
  let u: URL
  try {
    u = new URL(url, origin)
  } catch {
    return false
  }
  if (u.origin !== origin || init.credentials === 'omit' || hasAuthorization(init.headers)) return false
  const p = u.pathname
  return p.startsWith('/api/community/') && !/^\/api\/community\/(?:nonce|login|owner)(?:\/|$)/.test(p)
}

type FetchHost = { fetch: typeof fetch; location: { origin: string } }
const WATCHED = Symbol.for('mb.session.fetch')

/** Notes every 401 from a holder route in `s`, whichever part of the site asked. Once per window. */
export function watchFetch(host: FetchHost, s: Session = session) {
  const orig = host.fetch as typeof fetch & { [WATCHED]?: true }
  if (orig[WATCHED]) return
  const watched = (async (input: RequestInfo | URL, init?: RequestInit) => {
    const ticket = s.ticket()
    const r = await orig.call(host, input, init)
    if (r.status === 401) {
      const req = typeof Request !== 'undefined' && input instanceof Request ? input : null
      const url = req ? req.url : input instanceof URL ? input.href : String(input)
      if (holderRoute(url, host.location.origin, { credentials: init?.credentials ?? req?.credentials, headers: (init?.headers ?? req?.headers) as HeadersLike })) s.refused(ticket)
    }
    return r
  }) as typeof fetch & { [WATCHED]?: true }
  watched[WATCHED] = true
  host.fetch = watched
}

type TabHost = {
  BroadcastChannel?: typeof BroadcastChannel
  localStorage?: Storage
  addEventListener: (t: 'storage', f: (e: StorageEvent) => void) => void
  removeEventListener: (t: 'storage', f: (e: StorageEvent) => void) => void
}

/** Tells the other tabs of this site, and hears them: a BroadcastChannel, else a storage event. Returns the way to stop. */
export function connectTabs(host: TabHost, s: Session = session): () => void {
  if (host.BroadcastChannel) {
    const ch = new host.BroadcastChannel(SESSION_CHANNEL)
    ch.onmessage = (e: MessageEvent) => s.receive(e.data)
    s.connect((m) => ch.postMessage(m))
    return () => {
      s.connect(null)
      ch.close()
    }
  }
  const store = host.localStorage
  if (!store) return () => {}
  const hear = (e: StorageEvent) => {
    if (e.key !== SESSION_CHANNEL || !e.newValue) return
    try {
      s.receive(JSON.parse(e.newValue))
    } catch {
      // Not ours.
    }
  }
  host.addEventListener('storage', hear)
  s.connect((m) => {
    try {
      // A new value every time (the storage event fires only on a change).
      store.setItem(SESSION_CHANNEL, JSON.stringify({ ...m, at: Date.now(), n: Math.random() }))
    } catch {
      // Storage off: this tab only.
    }
  })
  return () => {
    s.connect(null)
    host.removeEventListener('storage', hear)
  }
}
