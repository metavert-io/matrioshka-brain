// The leaderboard's Breadth column (breadth item 9): a narrative's breadth
// class with its swatch (the treemap's breadth colour), and how many entities
// made half of its early buying; the brain's words on hover and to screen
// readers. "Not known" rows say why in plain words.
import { CLASS_WORDS, breadthFill, halfWords, type BreadthRow } from './breadth'

export function BreadthCell({ r }: { r: BreadthRow | undefined }) {
  if (!r) return <span className="text-xs text-muted">no breadth yet</span>
  const known = r.class === 'broad' || r.class === 'some' || r.class === 'few'
  return (
    <span className="flex flex-col text-xs" data-breadth={r.class} title={r.words} aria-label={`Breadth: ${r.words}`}>
      <span className="inline-flex items-center gap-1.5 whitespace-nowrap">
        <svg width="10" height="10" aria-hidden="true" className="shrink-0">
          <rect x="0.5" y="0.5" width="9" height="9" rx="2" fill={breadthFill(r.class)} stroke="var(--c-axis)" strokeWidth={known ? 0 : 1} />
        </svg>
        <span className={known ? '' : 'text-muted'}>{CLASS_WORDS[r.class]}</span>
      </span>
      {known && <span className="text-muted tabular-nums">{halfWords(r.nakamoto)}</span>}
    </span>
  )
}
