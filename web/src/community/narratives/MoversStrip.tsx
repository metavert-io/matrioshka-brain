// The Brain Cam's narrative strip: this week's top movers by
// rank (▲3, ▼2, new) with their stage, each opening its narrative; read
// every minute; out of the way while it loads or when the brain has none.
// The broadcast's copy (`BroadcastMovers`, #/braincam/stream?broadcast=1)
// is text only and names big narratives alone (the site's own list, never a
// tag made from a coin's outside text: threat model TM-43), ranked among
// themselves, sized with the broadcast's frame.
import { useEffect, useState } from 'react'
import { STAGE_WORDS } from './narratives'
import { Chip } from './TagChips'
import { moverWords, movers, vizApi, type Mover, type Movement } from './viz'

const EVERY_MS = 60_000

function useMovement(): Movement | null {
  const [m, setM] = useState<Movement | null>(null)
  useEffect(() => {
    let live = true
    const read = () => void vizApi.movement(7).then((v) => live && v && setM(v))
    read()
    const id = setInterval(read, EVERY_MS)
    return () => {
      live = false
      clearInterval(id)
    }
  }, [])
  return m
}

const mark = (x: Mover) => (x.isNew ? 'New' : (x.change ?? 0) > 0 ? `▲${x.change}` : `▼${-(x.change ?? 0)}`)

export function MoversStrip() {
  const m = useMovement()
  const list = m ? movers(m, 5, false) : []
  if (!list.length) return null
  return (
    <section data-testid="braincam-movers" aria-label="Narratives moving this week" className="flex flex-wrap items-center gap-x-3 gap-y-2 rounded-xl border border-line bg-card px-4 py-2.5">
      <h2 className="text-xs font-medium tracking-wide text-muted uppercase">Moving this week</h2>
      <ul className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
        {list.map((x) => (
          <li key={x.tag.slug} data-mover={x.tag.slug} className="flex items-center gap-1.5 text-sm">
            <span className="num text-xs font-medium tabular-nums" aria-label={x.isNew ? 'new this week' : `${(x.change ?? 0) > 0 ? 'up' : 'down'} ${Math.abs(x.change ?? 0)} places`}>
              {mark(x)}
            </span>
            <Chip t={x.tag} />
            {x.stage && <span className="text-xs text-muted">{STAGE_WORDS[x.stage].toLowerCase()}</span>}
          </li>
        ))}
      </ul>
      <a href="#/narratives" className="ml-auto text-xs">
        All narratives ›
      </a>
    </section>
  )
}

/** A size in the 1920-wide design, scaled with the frame (BroadcastHud's rule). */
const b = (px: number, min = Math.round(px * 0.5)) => `max(${min}px, ${(px / 19.2).toFixed(3)}cqw)`

/** The broadcast's line: big narratives only, text only, under today's counts. */
export function BroadcastMovers({ right }: { right: string }) {
  const m = useMovement()
  const list = m ? movers(m, 3, true) : []
  if (!list.length) return null
  return (
    <div data-testid="braincam-broadcast-movers" className="absolute flex flex-col items-end text-right" style={{ right, top: b(196, 60), maxWidth: b(1000), gap: b(2, 1) }}>
      <p className="font-medium uppercase" style={{ fontSize: b(18, 8), letterSpacing: '0.16em', color: 'rgba(255,255,255,0.6)' }}>
        Narratives this week
      </p>
      <p className="truncate text-white" style={{ fontSize: b(22, 9), lineHeight: 1.25, maxWidth: '100%' }}>
        {list.map((x) => moverWords(x, STAGE_WORDS)).join('  ·  ')}
      </p>
    </div>
  )
}
