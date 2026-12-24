// The Brain Cam's broadcast view (#/braincam/stream?broadcast=1): what the
// pump.fun livestream shows, played by a browser nobody is watching. So it
// has no pointer UI, words big enough for pump.fun's small player, and it
// heals itself: it reloads when the feed has failed for FEED_STALL_MS, and
// when a newer build of the site is deployed (the main script's hashed name
// in a fresh copy of / differs from the one this page loaded). The pure
// pieces are here; the heads-up display is BroadcastHud.tsx, the reloading
// hook (useSelfHeal) is in BrainCam.tsx.
import type { Mind, MindEvent } from './mind.ts'
import type { TagRef } from '../narratives/tags.ts'

/** What a holder's question is called on the broadcast, instead of its words. */
export const HOLDERS_QUESTION = 'a holder’s question'

/** Only the big narratives (the site's own fixed list), never a cultural tag made from outside text. */
export const bigOnly = (tags: TagRef[] | undefined): TagRef[] | undefined => tags?.filter((t) => t.parent == null)

/** An event as the broadcast shows it: a research event about a holder's question without its words; big
 * narratives only. */
function eventForBroadcast(e: MindEvent): MindEvent {
  const text = e.kind === 'research' && e.holders ? `${e.state === 'done' ? 'Finished researching' : 'Researching'} round ${e.round ?? 0}: ${HOLDERS_QUESTION}.` : e.text
  return { ...e, text, tags: bigOnly(e.tags) }
}

/** The feed as the broadcast shows it (threat model TM-43): the pump.fun stream carries no words a holder wrote
 * (a holder's question in the vote, the research it chose and that research's write-up) and no tag made from a
 * coin's outside text; wherever it names a coin, the symbol is plain letters and digits (`coinName`). */
export function forBroadcast(m: Mind): Mind {
  const r = m.research
  return {
    ...m,
    events: m.events.map(eventForBroadcast),
    research: r && (r.picked_by === 'holders' ? { ...r, title: 'A holder’s question', text: '', memos: [], tags: bigOnly(r.tags) } : { ...r, tags: bigOnly(r.tags) }),
    vote: m.vote && { ...m.vote, top: m.vote.top.map((q) => (q.holders ? { ...q, title: 'A holder’s question' } : q)) },
    race: m.race?.map((x) => ({ ...x, tags: bigOnly(x.tags) })),
    system1: { ...m.system1, last: m.system1.last && eventForBroadcast(m.system1.last), watching: m.system1.watching?.map((x) => ({ ...x, tags: bigOnly(x.tags) })) },
  }
}

/** How long the feed may fail before the broadcast reloads. */
export const FEED_STALL_MS = 2 * 60_000
/** How often the broadcast checks for a newer build. */
export const BUILD_EVERY_MS = 5 * 60_000

/** The broadcast's 3D drawing scale: the scene's canvas draws at this share
 * of the frame's size (its pixel ratio) and the browser scales it up, so a
 * streamer without a GPU (software rendering, whose cost follows the pixels)
 * keeps its frame rate; the words over it stay full size and sharp.
 * `&scale=` sets it on the machine, within SCALE_MIN–SCALE_MAX. */
export const BROADCAST_SCALE = 0.6
export const SCALE_MIN = 0.4
export const SCALE_MAX = 1

/** `&scale=`'s value, clamped; the default when absent or not a number. */
export function broadcastScale(v: string | null): number {
  const x = v == null || v.trim() === '' ? NaN : Number(v)
  return Number.isFinite(x) ? Math.min(SCALE_MAX, Math.max(SCALE_MIN, x)) : BROADCAST_SCALE
}

/** The broadcast's glow (bloom): drawn at this share of the scene's own
 * size, the regular view's 0.5 being the most; 0 leaves it out. On a
 * software renderer the glow's blur passes cost about as much as the scene,
 * so the broadcast draws it smaller (it is soft anyway). `&bloom=` sets it. */
export const BROADCAST_BLOOM = 0.25
export const BLOOM_MAX = 0.5

/** `&bloom=`'s value: 0 (off) or 0.1–BLOOM_MAX; the default when absent or not a number. */
export function broadcastBloom(v: string | null): number {
  const x = v == null || v.trim() === '' ? NaN : Number(v)
  if (!Number.isFinite(x)) return BROADCAST_BLOOM
  return x <= 0 ? 0 : Math.min(BLOOM_MAX, Math.max(0.1, x))
}

/** The Brain Cam's modes from the hash's part after `braincam/`: `stream`
 * fills the window; `stream?broadcast=1` is the broadcast view, its scene
 * drawn at `scale` and its glow at `bloom` (elsewhere 1 and the regular 0.5). */
export function braincamMode(part: string | undefined): { stream: boolean; broadcast: boolean; scale: number; bloom: number } {
  const [path, query = ''] = (part ?? '').split('?')
  const stream = path === 'stream'
  const q = new URLSearchParams(query)
  const flag = q.get('broadcast')
  const broadcast = stream && flag != null && !['0', 'false', 'no', 'off'].includes(flag.toLowerCase())
  return broadcast
    ? { stream, broadcast, scale: broadcastScale(q.get('scale')), bloom: broadcastBloom(q.get('bloom')) }
    : { stream, broadcast, scale: 1, bloom: BLOOM_MAX }
}

/** The main script's address in a page's HTML (Vite's /assets/index-<hash>.js). */
export function mainScript(html: string): string | null {
  for (const tag of html.match(/<script\b[^>]*>/gi) ?? []) {
    if (!/\btype=["']module["']/i.test(tag)) continue
    const src = /\bsrc=["']([^"']+)["']/i.exec(tag)
    if (src) return src[1]
  }
  return null
}

/** A newer build is served: both scripts known, and different. */
export function newerBuild(loaded: string | null, served: string | null): boolean {
  return !!loaded && !!served && loaded !== served
}

/** The feed has failed (or not answered) for FEED_STALL_MS since its last
 * good answer, or since the page loaded. */
export function feedStalled(lastOk: number, now: number): boolean {
  return now - lastOk >= FEED_STALL_MS
}

/** The coin's pump.fun page while its livestream is on, else null. */
export function pumpLive(m: Pick<Mind, 'stream'> | null | undefined): string | null {
  const s = m?.stream
  return s?.live === true && /^https:\/\/pump\.fun\/coin\/[1-9A-HJ-NP-Za-km-z]{32,48}$/.test(s.url) ? s.url : null
}
