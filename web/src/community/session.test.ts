// The site's shared session (session.ts): one copy of who is signed in that
// every surface follows. Signing out on one surface signs out all of them
// (the epoch moves, so each reads again), other tabs hear it, a holder
// route's 401 ends it, and a read or a 401 that raced with a sign-in or out,
// an expiry, or a newer read can't undo it. Sign-out happens only once the
// brain has ended the session; the wallet it disconnects is only the
// holder's, never in the owner's Live view.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { connectTabs, createSession, holderRoute, meFor, requests, sameSession, session as siteSession, watchFetch, withTimeout, type SessionMessage } from './session.ts'
import { ApiError } from './api.ts'
import { SIGN_OUT_FAILED, forgetWallets, retryMs, signOutEverywhere } from './sessionHooks.ts'
import { refreshAskInfo, askInfoNow } from './ask/ask.ts'
import * as askFx from './ask/askFixtures.ts'
import { signIn } from './siws.ts'
import { ed25519 } from '@noble/curves/ed25519.js'
import { PublicKey } from '@solana/web3.js'
import * as fx from './fixtures.ts'

const A = '4owyTjiWF9vpjn6pbF5F3pMrigkiYVVfT8BPwGSJoAt5'
const B = '9xQeWvG816bUx9EPjHmaT23yvVM2ZWbrrpZb9PusVFin'
const ORIGIN = 'https://pump-matrioshka.metavert.io'
const SECRET = new Uint8Array(32).fill(5)

/** A session with what it posts to the other tabs and how often its listeners ran. */
function made() {
  const s = createSession()
  const posted: SessionMessage[] = []
  s.connect((m) => posted.push(m))
  let calls = 0
  s.subscribe(() => calls++)
  return { s, posted, calls: () => calls }
}

test('the first read only sets what is known; every later change moves the epoch once, and listeners hear each', () => {
  const { s, posted, calls } = made()
  assert.deepEqual(s.now(), { status: 'unknown', wallet: null, epoch: 0 })
  s.read(A, s.ticket())
  assert.deepEqual(s.now(), { status: 'in', wallet: A, epoch: 0 })
  assert.equal(calls(), 1)
  // The same again: nothing changes, nobody is told.
  s.read(A, s.ticket())
  assert.equal(calls(), 1)
  // Signed out here: every surface follows (the epoch moves) and the other tabs are told it was the holder.
  s.signedOut()
  assert.deepEqual(s.now(), { status: 'out', wallet: null, epoch: 1 })
  assert.deepEqual(posted, [{ kind: 'out', by: 'user' }])
  s.signedIn(B)
  assert.deepEqual(s.now(), { status: 'in', wallet: B, epoch: 2 })
  assert.deepEqual(posted.at(-1), { kind: 'in', wallet: B })
  // A later read that finds another wallet (signed in elsewhere without a message) moves it too.
  s.read(A, s.ticket())
  assert.deepEqual(s.now(), { status: 'in', wallet: A, epoch: 3 })
  assert.equal(calls(), 4)
})

test('a read or a 401 for a request sent before a sign-in or sign-out is ignored', () => {
  const { s } = made()
  s.read(null, s.ticket())
  const before = s.ticket()
  s.signedIn(A)
  // GET /me sent before the sign-in answers 401: it doesn't sign the holder out again.
  s.read(null, before)
  s.refused(before)
  assert.deepEqual(s.now(), { status: 'in', wallet: A, epoch: 1 })
  const beforeOut = s.ticket()
  s.signedOut()
  // A read sent while still signed in answers after the sign-out: it doesn't sign back in.
  s.read(A, beforeOut)
  assert.equal(s.now().status, 'out')
})

test('the first read only learns what already was: a 401 to a request sent before it still ends the session (review F7)', () => {
  const { s } = made()
  // On load: the bell's inbox and GET /me start together; /me answers first, signed in.
  const me = s.ticket()
  const inbox = s.ticket()
  s.read(A, me)
  assert.equal(s.now().status, 'in')
  // The session had been revoked on the brain: the inbox's 401 counts (an expiry, so every surface reads again).
  s.refused(inbox)
  assert.deepEqual(s.now(), { status: 'out', wallet: null, epoch: 1 })
  // A real change still moves the generation: a 401 to a request from before a sign-in is ignored.
  const old = s.ticket()
  s.signedIn(B)
  s.refused(old)
  assert.equal(s.now().status, 'in')
})

test('a request made for the signed-in wallet counts only while that session lasts (review F4)', () => {
  const { s } = made()
  s.read(A, s.ticket())
  const same = sameSession(s)
  assert.equal(same(), true)
  s.read(A, s.ticket())
  assert.equal(same(), true, 'the same wallet read again changes nothing')
  s.signedOut()
  s.signedIn(B)
  assert.equal(same(), false, 'another wallet since: the answer is the last wallet’s')
})

test('a read that never answers fails after its time, so the session is read again (review F5)', async () => {
  const never = new Promise<string>(() => {})
  const r = await withTimeout(never, 10).then(
    () => 'answered',
    (e: Error) => e.message,
  )
  assert.equal(r, 'timed out')
  assert.equal(await withTimeout(Promise.resolve('me'), 1000), 'me')
  await assert.rejects(withTimeout(Promise.reject(new Error('down')), 1000), /down/)
})

test('the brain ending the session moves the generation: a /me read pending then can’t sign the holder back in (review F2)', () => {
  const { s, posted } = made()
  s.read(A, s.ticket())
  // GET /me goes out; meanwhile another holder request goes out and is refused (the session expired).
  const me = s.ticket()
  const other = s.ticket()
  s.refused(other)
  assert.deepEqual(s.now(), { status: 'out', wallet: null, epoch: 1 })
  assert.deepEqual(posted, [{ kind: 'out', by: 'server' }])
  // The /me answer, read by the brain before it expired, arrives last.
  s.read(A, me)
  assert.deepEqual(s.now(), { status: 'out', wallet: null, epoch: 1 })
  // Any change by a read moves it too: an older answer can't undo a newer read's.
  const s2 = made().s
  s2.read(null, s2.ticket())
  const old = s2.ticket()
  s2.read(B, s2.ticket())
  s2.refused(old)
  assert.deepEqual(s2.now(), { status: 'in', wallet: B, epoch: 1 })
})

test('two /me reads answering out of order: the one sent last wins (review F3)', () => {
  const { s } = made()
  s.read(A, s.ticket())
  const first = s.ticket()
  const second = s.ticket()
  // The second (sent later) says signed out and arrives first; the first's late "signed in" is older news.
  s.read(null, second)
  s.read(A, first)
  assert.deepEqual(s.now(), { status: 'out', wallet: null, epoch: 1 })
  // And the other way round with no change: the newer "signed in" stands against an older "signed out".
  const { s: t } = made()
  t.read(A, t.ticket())
  const a = t.ticket()
  const b = t.ticket()
  t.read(A, b)
  t.read(null, a)
  t.refused(a)
  assert.deepEqual(t.now(), { status: 'in', wallet: A, epoch: 0 })
})

test('what the Holders page shows of its last read: nothing once signed out, nothing yet while another wallet is signed in (review F5)', () => {
  const me = { wallet: A, weight: 1 }
  assert.equal(meFor({ status: 'out', wallet: null }, me), null)
  assert.equal(meFor({ status: 'in', wallet: A }, me), me)
  assert.equal(meFor({ status: 'in', wallet: B }, me), undefined)
  assert.equal(meFor({ status: 'unknown', wallet: null }, me), me)
  assert.equal(meFor({ status: 'in', wallet: B }, null), null)
  assert.equal(meFor({ status: 'in', wallet: B }, undefined), undefined)
})

test('a surface’s own reads: only the latest counts, and none from before the session changed (review F11)', () => {
  const { s } = made()
  s.read(A, s.ticket())
  const r = requests(s)
  const one = r.start()
  const two = r.start()
  assert.equal(one.fresh(), false, 'overtaken by a later read')
  assert.equal(two.fresh(), true)
  s.signedOut()
  assert.equal(two.fresh(), false, 'the session changed while it ran')
  assert.equal(r.start().fresh(), true)
  // A change from one wallet to another counts too.
  const three = r.start()
  s.receive({ kind: 'in', wallet: B })
  s.receive({ kind: 'in', wallet: A })
  assert.equal(three.fresh(), false)
})

test('a holder route refusing (401): the session ended on the brain; the other tabs hear it was the brain, not the holder', () => {
  const { s, posted } = made()
  s.read(A, s.ticket())
  s.refused(s.ticket())
  assert.deepEqual(s.now(), { status: 'out', wallet: null, epoch: 1 })
  assert.deepEqual(posted, [{ kind: 'out', by: 'server' }])
  // Already out: nothing more.
  s.refused(s.ticket())
  assert.equal(posted.length, 1)
  // Not known yet (a first visit): a 401 just says signed out, with no epoch to move and no message.
  const fresh = made()
  fresh.s.refused(fresh.s.ticket())
  assert.deepEqual(fresh.s.now(), { status: 'out', wallet: null, epoch: 0 })
  assert.deepEqual(fresh.posted, [])
})

test('another tab: a sign-in or sign-out there shows here; only a holder’s sign-out disconnects this tab’s wallet', () => {
  const { s, posted } = made()
  const disconnected: (string | null)[] = []
  s.onSignedOutElsewhere((w) => disconnected.push(w))
  s.read(null, s.ticket())
  const t = s.ticket()
  s.receive({ kind: 'in', wallet: A })
  assert.deepEqual(s.now(), { status: 'in', wallet: A, epoch: 1 })
  // A read this tab sent before hearing it can't undo it.
  s.read(null, t)
  assert.equal(s.now().status, 'in')
  s.receive({ kind: 'out', by: 'server' })
  assert.equal(s.now().status, 'out')
  assert.deepEqual(disconnected, [], 'the session expired: the wallet stays, so signing in again is one click')
  s.receive({ kind: 'in', wallet: A })
  s.receive({ kind: 'out', by: 'user' })
  assert.deepEqual(disconnected, [A], 'the wallet that was signed in here')
  // Heard, never echoed back.
  assert.deepEqual(posted, [])
  // Anything else is ignored.
  for (const junk of [null, 'out', { kind: 'in' }, { kind: 'in', wallet: 3 }, { kind: 'maybe' }]) s.receive(junk)
  assert.deepEqual(s.now(), { status: 'out', wallet: null, epoch: 4 })
})

test('which 401s end the session: this site’s holder routes with the cookie, not signing in, the owner’s pages or keyed calls', () => {
  for (const p of ['/api/community/me', '/api/community/vote', '/api/community/watch/inbox', '/api/community/ask/conversations', '/api/community/facts/me/trades?coin=x', '/api/community/forensics/wallet/x'])
    assert.equal(holderRoute(p, ORIGIN), true, p)
  assert.equal(holderRoute(`${ORIGIN}/api/community/me`, ORIGIN), true)
  for (const p of ['/api/community/nonce?wallet=x', '/api/community/login', '/api/community/owner/tags', '/api/community/owner', '/api/status', '/api/v1/pools', '/api/communityx/me', 'https://evil.example/api/community/me'])
    assert.equal(holderRoute(p, ORIGIN), false, p)
  assert.equal(holderRoute('/api/community/me', ORIGIN, { credentials: 'omit' }), false)
  assert.equal(holderRoute('/api/community/share/x', ORIGIN, { headers: { Authorization: 'Bearer t' } }), false)
  assert.equal(holderRoute('/api/community/share/x', ORIGIN, { headers: [['authorization', 'Bearer t']] }), false)
  assert.equal(holderRoute('/api/community/share/x', ORIGIN, { headers: new Headers({ authorization: 'Bearer t' }) }), false)
  assert.equal(holderRoute('/api/community/watch', ORIGIN, { credentials: 'same-origin', headers: { 'content-type': 'application/json' } }), true)
})

test('watchFetch: whichever part of the site asked, a holder route’s 401 signs the session out; once per window', async () => {
  const s = createSession()
  s.read(A, s.ticket())
  const answers: Record<string, number> = { '/api/community/me': 200, '/api/community/watch/inbox': 401, '/api/community/owner/tags': 401 }
  let asked = 0
  const host = {
    location: { origin: ORIGIN },
    fetch: (async (input: RequestInfo | URL) => {
      asked++
      const path = new URL(input instanceof Request ? input.url : String(input), ORIGIN).pathname
      return new Response('{}', { status: answers[path] ?? 404 })
    }) as typeof fetch,
  }
  watchFetch(host, s)
  const once = host.fetch
  watchFetch(host, s)
  assert.equal(host.fetch, once, 'wrapped once')
  assert.equal((await host.fetch('/api/community/me')).status, 200)
  assert.equal(s.now().status, 'in')
  // The owner's pages answer 401 for a wrong owner token: not the holder's session.
  assert.equal((await host.fetch('/api/community/owner/tags')).status, 401)
  assert.equal(s.now().status, 'in')
  // The bell's read refused: the session is gone, everywhere.
  const r = await host.fetch(new Request(`${ORIGIN}/api/community/watch/inbox`))
  assert.equal(r.status, 401, 'the answer passes through unchanged')
  assert.deepEqual(s.now(), { status: 'out', wallet: null, epoch: 1 })
  assert.equal(asked, 3)
})

test('between tabs: a BroadcastChannel where there is one, else a storage event', () => {
  // Two tabs on one channel.
  const peers = new Set<FakeChannel>()
  class FakeChannel {
    onmessage: ((e: MessageEvent) => void) | null = null
    name: string
    constructor(name: string) {
      this.name = name
      peers.add(this)
    }
    postMessage(data: unknown) {
      for (const p of peers) if (p !== this && p.name === this.name) p.onmessage?.({ data } as MessageEvent)
    }
    close() {
      peers.delete(this)
    }
  }
  const tab = () => ({ BroadcastChannel: FakeChannel as unknown as typeof BroadcastChannel, addEventListener() {}, removeEventListener() {} })
  const one = createSession()
  const two = createSession()
  const stopOne = connectTabs(tab(), one)
  connectTabs(tab(), two)
  one.signedIn(A)
  assert.deepEqual(two.now(), { status: 'in', wallet: A, epoch: 1 })
  two.signedOut()
  assert.deepEqual(one.now(), { status: 'out', wallet: null, epoch: 2 })
  stopOne()
  two.signedIn(B)
  assert.equal(one.now().status, 'out', 'stopped: no longer hears')

  // No BroadcastChannel: localStorage, heard by the other tab as a storage event (never by itself).
  const items = new Map<string, string>()
  const hearers: ((e: StorageEvent) => void)[] = []
  const storage = { setItem: (k: string, v: string) => items.set(k, v) } as unknown as Storage
  const old = (writer: number) => ({
    localStorage: {
      setItem: (k: string, v: string) => {
        storage.setItem(k, v)
        hearers.forEach((h, i) => i !== writer && h({ key: k, newValue: v } as StorageEvent))
      },
    } as unknown as Storage,
    addEventListener: (_t: 'storage', f: (e: StorageEvent) => void) => void hearers.push(f),
    removeEventListener() {},
  })
  const three = createSession()
  const four = createSession()
  connectTabs(old(0), three)
  connectTabs(old(1), four)
  three.signedIn(A)
  assert.deepEqual(four.now(), { status: 'in', wallet: A, epoch: 1 })
  four.signedOut()
  four.signedOut()
  assert.equal(three.now().status, 'out')
  assert.match(items.get('mb.session') ?? '', /"kind":"out"/)
})

test('a sign-in tells the whole site who signed in (siws.ts); one the brain refuses tells nobody', async () => {
  const wallet = new PublicKey(ed25519.getPublicKey(SECRET)).toBase58()
  const deps = (login: () => Promise<unknown>) => ({
    nonce: async () => fx.nonce(wallet, Date.UTC(2026, 11, 16, 14, 0, 0)),
    signMessage: async (b: Uint8Array) => ed25519.sign(b, SECRET),
    login,
    hostname: fx.DOMAIN,
  })
  await assert.rejects(signIn(wallet, deps(async () => Promise.reject(new Error('HTTP 401')))))
  assert.deepEqual(siteSession.now(), { status: 'unknown', wallet: null, epoch: 0 })
  await signIn(wallet, deps(async () => ({ wallet })))
  assert.deepEqual(siteSession.now(), { status: 'in', wallet, epoch: 1 })
})

test('sign-out only once the brain ended the session: a failed logout keeps everything and says so (review F1)', async () => {
  const run = async (logout: () => Promise<unknown>) => {
    const { s, posted } = made()
    s.read(A, s.ticket())
    const forgot: (string | null)[] = []
    let here = 0
    const result = await signOutEverywhere(() => here++, { logout, forget: (w) => forgot.push(w), s }).then(
      () => 'ok',
      (e: Error) => e.message,
    )
    return { result, state: s.now(), posted, forgot, here }
  }
  // The brain unreachable, or an error: still signed in everywhere, no wallet touched, no tab told.
  for (const fail of [() => Promise.reject(new TypeError('Failed to fetch')), () => Promise.reject(new ApiError('/logout', 500, null))]) {
    const r = await run(fail)
    assert.equal(r.result, SIGN_OUT_FAILED)
    assert.deepEqual(r.state, { status: 'in', wallet: A, epoch: 0 })
    assert.deepEqual([r.posted, r.forgot, r.here], [[], [], 0])
  }
  // Signed out: the holder's wallet goes, every tab hears.
  const ok = await run(() => Promise.resolve({ signed_out: true }))
  assert.equal(ok.result, 'ok')
  assert.deepEqual(ok.state, { status: 'out', wallet: null, epoch: 1 })
  assert.deepEqual([ok.posted, ok.forgot, ok.here], [[{ kind: 'out', by: 'user' }], [A], 1])
  // A 401: the session was already gone, so it's signed out too.
  const gone = await run(() => Promise.reject(new ApiError('/logout', 401, null)))
  assert.equal(gone.result, 'ok')
  assert.equal(gone.state.status, 'out')
  // A 401 that watchFetch saw first (it signs the session out before the logout's answer is caught): the holder's
  // wallet is still the one forgotten (review F3).
  {
    const { s } = made()
    s.read(A, s.ticket())
    const t = s.ticket()
    const forgot: (string | null)[] = []
    await signOutEverywhere(undefined, {
      logout: () => {
        s.refused(t)
        return Promise.reject(new ApiError('/logout', 401, null))
      },
      forget: (w) => forgot.push(w),
      s,
    })
    assert.deepEqual(forgot, [A])
  }
})

test('forgetting wallets: only the signed-out holder’s account, never another wallet and never in the owner’s Live view (review F7)', () => {
  const made = (name: string, address: string | null) => {
    const w = { name, chains: ['solana:mainnet'], accounts: address ? [{ address }] : [], features: {} as Record<string, unknown>, off: 0 }
    w.features['standard:disconnect'] = { disconnect: async () => void w.off++ }
    return w
  }
  const store = (chosen: string) => {
    const m = new Map([['walletName', JSON.stringify(chosen)]])
    return { getItem: (k: string) => m.get(k) ?? null, removeItem: (k: string) => void m.delete(k), m }
  }
  const holder = made('Phantom', A)
  const owner = made('Backpack', B)
  const idle = made('Solflare', null)
  const st = store('Phantom')
  assert.deepEqual(forgetWallets(A, [holder, owner, idle], st, '#/holders'), ['Phantom'])
  assert.deepEqual([holder.off, owner.off, idle.off], [1, 0, 0])
  assert.equal(st.m.has('walletName'), false, 'the holder’s wallet was the one chosen last: forgotten')
  // The owner's wallet chosen last stays remembered when the holder's goes.
  const st2 = store('Backpack')
  forgetWallets(A, [holder, owner], st2, '#/')
  assert.equal(st2.m.get('walletName'), '"Backpack"')
  // In the Live view nothing is touched, even the same wallet; nor without a holder.
  const st3 = store('Phantom')
  assert.deepEqual(forgetWallets(A, [holder], st3, '#/live'), [])
  assert.deepEqual(forgetWallets(null, [holder], st3, '#/holders'), [])
  assert.equal(holder.off, 2)
  assert.equal(st3.m.has('walletName'), true)
  // Not a Solana wallet: left alone.
  const eth = { ...made('Other', A), chains: ['ethereum:1'] }
  assert.deepEqual(forgetWallets(A, [eth], store('Other'), '#/'), [])
})

test('a first session read that fails is tried again soon, backing off to a minute (review F6)', () => {
  assert.deepEqual([1, 2, 3, 4, 5, 6, 7, 10].map(retryMs), [2000, 4000, 8000, 16_000, 32_000, 60_000, 60_000, 60_000])
})

test('Ask’s info: a read the session changed under, or a later read overtook, never lands (review F11)', async () => {
  const pending: { url: string; done: (v: unknown) => void }[] = []
  const real = globalThis.fetch
  globalThis.fetch = ((url: string) =>
    new Promise((done) => pending.push({ url, done: (v) => done(new Response(JSON.stringify(v), { status: 200 })) }))) as typeof fetch
  try {
    const now = Date.now()
    siteSession.receive({ kind: 'in', wallet: askFx.WALLET })
    // Read while signed in; the holder signs out in another tab before the answer comes.
    const first = refreshAskInfo()
    siteSession.receive({ kind: 'out', by: 'server' })
    const second = refreshAskInfo()
    pending[1].done(askFx.signedOut(now))
    await second
    pending[0].done(askFx.ready(now))
    await first
    assert.equal(askInfoNow()?.signed_in, false, 'the signed-in answer from before the sign-out was dropped')
    // Two reads in one session: the later one's answer stands even when the earlier one answers after it.
    const a = refreshAskInfo()
    const b = refreshAskInfo()
    pending[3].done(askFx.signedOut(now))
    await b
    pending[2].done(askFx.ready(now))
    await a
    assert.equal(askInfoNow()?.signed_in, false)
  } finally {
    globalThis.fetch = real
  }
})
