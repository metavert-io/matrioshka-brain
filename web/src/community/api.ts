// The community API client. The session is the `mbc_session` cookie (HttpOnly,
// Path=/api/community), so every call sends same-origin credentials; POSTs
// carry JSON (the brain refuses others, and checks the Origin header the
// browser adds).
import type { BadgeInfo, Claim, Sent } from './badge.ts'
import type { Community, Me, Nonce, QuestionAnswer, Round, VisionLink } from './community.ts'
import type { Stakers } from './stakers.ts'

/** An API error: `message` keeps "HTTP <code>" for plainError(); `detail` is the brain's own words. */
export class ApiError extends Error {
  status: number
  detail: string | null
  constructor(path: string, status: number, detail: string | null) {
    super(`/community${path}: HTTP ${status}`)
    this.status = status
    this.detail = detail
  }
}

async function call<T>(method: 'GET' | 'POST', path: string, body?: unknown): Promise<T> {
  const r = await fetch(`/api/community${path}`, {
    method,
    credentials: 'same-origin',
    headers: body !== undefined ? { 'content-type': 'application/json' } : undefined,
    body: body !== undefined ? JSON.stringify(body) : undefined,
  })
  const v = (await r.json().catch(() => null)) as (T & { error?: string }) | null
  if (!r.ok) throw new ApiError(path, r.status, typeof v?.error === 'string' ? v.error : null)
  return v as T
}

export const communityApi = {
  overview: () => call<Community>('GET', ''),
  /** The signed-in wallet, or null when signed out (401). */
  me: () =>
    call<Me>('GET', '/me').catch((e: unknown) => {
      if (e instanceof ApiError && e.status === 401) return null
      throw e
    }),
  nonce: (wallet: string) => call<Nonce>('GET', `/nonce?wallet=${encodeURIComponent(wallet)}`),
  login: (wallet: string, signature: string, nonce: string) => call<unknown>('POST', '/login', { wallet, signature, nonce }),
  logout: () => call<unknown>('POST', '/logout', {}),
  vote: (candidate_id: number) => call<unknown>('POST', '/vote', { candidate_id }),
  ask: (text: string) => call<QuestionAnswer>('POST', '/questions', { text }),
  rounds: (limit = 12) => call<{ rounds: Round[] } | Round[]>('GET', `/rounds?limit=${limit}`).then((v) => (Array.isArray(v) ? v : v.rounds)),
  stakers: () => call<Stakers>('GET', '/stakers'),
  badge: () => call<BadgeInfo>('GET', '/badge').catch((e: unknown): BadgeInfo => {
    if (e instanceof ApiError && e.status === 404) return { enabled: false }
    throw e
  }),
  badgeClaim: () => call<Claim>('POST', '/badge/claim', {}),
  badgeSent: (signature: string) => call<Sent>('POST', '/badge/sent', { signature }),
  /** The film's short-lived link; null when no film is uploaded (`available: false`, or a 404). */
  visionLink: () =>
    call<VisionLink>('GET', '/vision/link').then(
      (v) => (v.available === false ? null : v),
      (e: unknown) => {
        if (e instanceof ApiError && e.status === 404) return null
        throw e
      },
    ),
}
