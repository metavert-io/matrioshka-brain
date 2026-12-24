// Ask the Brain's viral questions (items 1–8 and "Ask
// panel"): the suggested questions shown as chips under the input while a
// conversation is empty (a few at a time, turning), and the chain links an
// answer carries under it (each coin's card, its pool and token on Solscan,
// its graduation transaction, a wallet). Every link is built here from an
// address or a signature of the right shape (links.ts), never taken as a URL.
// No React here, so `npm test` runs it directly.
import { isAddress, isSignature, solscanLink } from '../links.ts'
import { parseRecord } from '../../proofs.ts'
import { jupiterUrl, type Swap } from '../swap/swap.ts'
import type { AskInfo, Evidence } from './ask.ts'

/** Chips shown at once, and how often they turn (ms). */
export const SUGGESTED_SHOWN = 3
export const SUGGESTED_TURN_MS = 7000
/** At most this many suggested questions are read (the server sends at most as many: SUGGESTED_MAX in ask/mod.rs), each at most this long. */
export const MAX_SUGGESTED = 16
const MAX_QUESTION = 120

/** The invisible characters that change direction or hide text (control characters become spaces first). */
const invisible = (c: number) => c === 0x7f || (c >= 0x200b && c <= 0x200f) || (c >= 0x202a && c <= 0x202e) || (c >= 0x2066 && c <= 0x2069)

/** The suggested questions to offer: text only, one line, cut, each once. */
export function suggestedOf(info: Pick<AskInfo, 'suggested'> | null | undefined): string[] {
  const out: string[] = []
  for (const q of Array.isArray(info?.suggested) ? info.suggested : []) {
    if (typeof q !== 'string') continue
    const t = [...q]
      .map((ch) => (ch.codePointAt(0) ?? 0) < 0x20 ? ' ' : ch)
      .filter((ch) => !invisible(ch.codePointAt(0) ?? 0))
      .join('')
      .replace(/\s+/g, ' ')
      .trim()
    if (!t || t.length > MAX_QUESTION || out.includes(t)) continue
    out.push(t)
    if (out.length === MAX_SUGGESTED) break
  }
  return out
}

/** The `n` questions shown from `start` on, wrapping round (fewer when there are fewer). */
export function suggestionWindow(list: string[], start: number, n = SUGGESTED_SHOWN): string[] {
  if (list.length <= n) return list
  const s = ((start % list.length) + list.length) % list.length
  return Array.from({ length: n }, (_, i) => list[(s + i) % list.length])
}

/** One coin's (or wallet's) chain links, as the brain sends them; `proof` is the brain's flag on it
 * (community:screen.<id>, from `receipts`) and `seal` the transaction that sealed it on Solana. */
export type ChainLink = { label: string; pool?: string; mint?: string; tx?: string; wallet?: string; proof?: string; seal?: string }

/** One link to show: to Solscan, opening the coin's card in the panel, or the flag's page on Proofs. */
export type LinkTarget = { text: string; href: string } | { text: string; card: string } | { text: string; proof: string }

/** A community flag's record exactly as the Proofs page names it (community:screen.12), else null. */
export function proofRecordOf(v: unknown): string | null {
  if (typeof v !== 'string' || !v.startsWith('community:')) return null
  const p = parseRecord(v)
  return 'record' in p && p.record === v ? p.record : null
}

const MAX_LINKS = 10

/** The checked fields a link may carry besides its label. */
const LINK_FIELDS = ['pool', 'mint', 'wallet', 'tx', 'proof', 'seal'] as const

/** Every evidence item's chain links, read safely: a label (cut, one line) and only real addresses and signatures;
 * the same coin or wallet once (a later lookup's checked fields, such as a flag's proof and seal from `receipts`,
 * added to the first one's); at most ten. */
export function chainLinksOf(evidence: Evidence[]): ChainLink[] {
  const out: ChainLink[] = []
  const byKey = new Map<string, ChainLink>()
  for (const e of evidence) {
    if (!Array.isArray(e?.links)) continue
    for (const l of e.links as unknown[]) {
      if (!l || typeof l !== 'object') continue
      const o = l as Record<string, unknown>
      const link: ChainLink = { label: typeof o.label === 'string' ? o.label.replace(/\s+/g, ' ').trim().slice(0, 24) : '' }
      for (const k of ['pool', 'mint', 'wallet'] as const) if (isAddress(o[k])) link[k] = o[k] as string
      if (isSignature(o.tx)) link.tx = o.tx as string
      const proof = proofRecordOf(o.proof)
      if (proof) link.proof = proof
      if (isSignature(o.seal)) link.seal = o.seal as string
      const key = link.pool ?? link.mint ?? link.wallet ?? link.tx
      if (!key) continue
      const had = byKey.get(key)
      if (had) {
        // The same coin again: keep the first, with what it lacked.
        for (const k of LINK_FIELDS) if (had[k] === undefined && link[k] !== undefined) had[k] = link[k]
        continue
      }
      if (out.length === MAX_LINKS) continue
      if (!link.label) link.label = `${key.slice(0, 4)}…${key.slice(-4)}`
      byKey.set(key, link)
      out.push(link)
    }
  }
  return out
}

/** What one coin's (or wallet's) links lead to, in the order shown; with the site's link settings (`swap`), a coin's
 * mint also opens Jupiter's swap page (a link only, never advice). */
export function linkTargets(l: ChainLink, swap?: Swap): LinkTarget[] {
  const out: LinkTarget[] = []
  const add = (text: string, href: string | null) => href && out.push({ text, href })
  if (l.pool) out.push({ text: 'card', card: l.pool })
  add('pool', l.pool ? solscanLink('account', l.pool) : null)
  add('token', l.mint ? solscanLink('token', l.mint) : null)
  // With a referral, the link's words say what the site earns (TM-54).
  if (swap) add(swap.referral ? `Jupiter (the site earns ${Number((swap.referral.fee_bps / 100).toFixed(2))}%)` : 'Jupiter', jupiterUrl(l.mint, swap))
  add('graduation', l.tx ? solscanLink('tx', l.tx) : null)
  add('wallet', l.wallet ? solscanLink('account', l.wallet) : null)
  if (l.proof) out.push({ text: 'proof', proof: l.proof })
  add('sealed', l.seal ? solscanLink('tx', l.seal) : null)
  return out
}

/** The line shown before sharing an answer that read the holder's own coins (the Share
 * button uses it). */
export const BAGS_SHARE_LINE = 'This shows coins you hold. Someone could use it to find your wallet.'

/** Whether an answer read the holder's own coins (`my_bags`): its evidence of kind `bags`. A shared copy shows the
 * coins, never amounts or the wallet (the brain never puts either in it). */
export const usesBags = (a: { evidence: Evidence[] }) => a.evidence.some((e) => e.kind === 'bags')
