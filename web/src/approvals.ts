// Requests from agents waiting for the owner's approval (Phase 7, 7.2):
// the API's shape and the plain words the Agents view shows.

export type ApprovalStatus = 'pending' | 'approved' | 'declined' | 'expired' | 'failed'

/** A row of `GET /api/approvals` (service approvals.rs `view`). */
export type Approval = {
  id: number
  action: 'calibrate.live' | 'model.promote' | 'kill.off' | 'mandate.change' | string
  summary: string
  requested_by: string
  created_at: string
  expires_at: string
  status: ApprovalStatus
  decided_by: string | null
  decided_at: string | null
  reason: string | null
  outcome: null | {
    done?: string
    refused?: string
    note?: string
    unsigned?: boolean
    summary?: string
    gates?: { gate: string; pass: boolean; detail: string }[]
  }
  done_at: string | null
  request: Record<string, unknown>
}

export type ApprovalList = { approvals: Approval[]; pending: number }

/** What each kind of request is, in a few words. */
export const ACTION_NAMES: Record<string, string> = {
  'calibrate.live': 'Real-money calibration trades',
  'model.promote': 'Promote a model',
  'kill.off': 'Turn the kill switch off',
  'mandate.change': 'Change a mandate limit',
}

export const actionName = (a: string) => ACTION_NAMES[a] ?? a

/** Who asked: the owner's own chat (which asks as `agent:chat.<conversation
 * id>`), or an agent by its key's name. */
export function asker(requestedBy: string) {
  const chat = /^agent:chat\.(\d+)$/.exec(requestedBy)
  if (chat) return `your chat (conversation ${chat[1]})`
  if (requestedBy.startsWith('agent:')) return `agent ${requestedBy.slice(6)}`
  return requestedBy
}

/** The pending requests (all of them) and the recent ones (any status, the
 * newest few) as one list, newest first. A request in both keeps the
 * version that has been decided: a request never goes back to pending. */
export function mergeApprovals(pending: Approval[], recent: Approval[]): ApprovalList {
  const byId = new Map<number, Approval>()
  for (const a of [...pending, ...recent]) {
    const seen = byId.get(a.id)
    if (!seen || seen.status === 'pending') byId.set(a.id, a)
  }
  const approvals = [...byId.values()].sort((a, b) => b.id - a.id)
  return { approvals, pending: approvals.filter((a) => a.status === 'pending').length }
}

/** How long a pending request has left: "in 23 h", "in 12 min", "expired". */
export function expiresIn(expiresAt: string, now: number) {
  const s = (Date.parse(expiresAt) - now) / 1000
  if (!Number.isFinite(s)) return '–'
  if (s <= 0) return 'expired'
  if (s < 90) return 'in under 2 min'
  if (s < 5400) return `in ${Math.round(s / 60)} min`
  return `in ${Math.round(s / 3600)} h`
}

/** Pending first (soonest to expire first), then the decided ones, newest first. */
export function splitApprovals(rows: Approval[], now: number) {
  const pending = rows.filter((r) => r.status === 'pending' && Date.parse(r.expires_at) > now).sort((a, b) => Date.parse(a.expires_at) - Date.parse(b.expires_at))
  const decided = rows.filter((r) => !pending.includes(r)).sort((a, b) => b.id - a.id)
  return { pending, decided }
}

/** What came of a request, in plain words. */
export function outcomeWords(a: Approval): string {
  const o = a.outcome ?? {}
  switch (a.status) {
    case 'pending':
      return 'Waiting for you.'
    case 'declined':
      return a.reason ? `Declined: ${a.reason}` : 'Declined.'
    case 'expired':
      return 'Expired before anyone decided.'
    case 'failed': {
      const failing = (o.gates ?? []).filter((g) => !g.pass).map((g) => g.detail)
      const why = o.refused ?? 'a check refused it'
      return `Approved, but not carried out: ${why}${failing.length ? ` (${failing.join('; ')})` : ''}`
    }
    case 'approved':
      if (o.unsigned) return `Approved. ${o.note ?? 'Your wallet still has to sign it in the Live view.'}`
      if (o.done) return `Done: ${o.done}.`
      return 'Approved; carrying it out…'
  }
}

export const STATUS_HEALTH: Record<ApprovalStatus, 'good' | 'warning' | 'serious' | 'critical'> = {
  pending: 'warning',
  approved: 'good',
  declined: 'serious',
  expired: 'critical',
  failed: 'critical',
}
