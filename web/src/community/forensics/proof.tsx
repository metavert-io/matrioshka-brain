// What a drawer shows for a link: its kind (icon and name), strength, line,
// the brain's sentence, the money path it follows, what else could explain it,
// its measured error rate and where the evidence is. And the money path on its
// own: wallet → hops → where the paths meet, each transfer with its amount in
// its own unit, ending at a wall where the path the brain followed stops.
import { Fragment } from 'react'
import { coinHref, evidenceLinks, hopAmount, otherEnd, short, typeLabel, walletHref, type Link, type PathHop } from './forensics'
import { lineStyle } from './graph'
import { ErrorBadge, FamilyIcon, LineChip, Marks, StrengthBars } from './vocab'

/** A wallet, shortened, opening its page (full address on hover). */
export function Addr({ a, page = true }: { a: string; page?: boolean }) {
  return page ? (
    <a href={walletHref(a)} className="num font-mono text-xs" title={a}>
      {short(a)}
    </a>
  ) : (
    <span className="num font-mono text-xs" title={a}>
      {short(a)}
    </span>
  )
}

/** A link with everything that shows it. `from`: the page's wallet (the line says the other end). */
export function LinkProof({ l, from }: { l: Link; from?: string }) {
  const ev = evidenceLinks(l)
  return (
    <li data-link={l.type} data-channel={l.channel} data-tier={l.tier} data-unvalidated={l.unvalidated ? 'yes' : undefined} data-internal={l.internal ? 'yes' : undefined} className="flex flex-col gap-1.5 border-b border-line/60 py-3 first:pt-0 last:border-b-0">
      <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
        <FamilyIcon family={l.family} />
        <span className="font-medium">{typeLabel(l.type)}</span>
        <StrengthBars strength={l.strength} word />
        <LineChip style={lineStyle(l)} />
        <Marks internal={l.internal} unvalidated={l.unvalidated} />
        {from && (
          <span className="text-xs text-muted">
            with <Addr a={otherEnd(l, from)} />
          </span>
        )}
      </div>
      <p>{l.words}</p>
      {l.path.length > 0 && <MoneyPath hops={l.path} />}
      <p className="text-xs text-muted">Could also be: {l.alternative}.</p>
      <div>
        <ErrorBadge rate={l.errorRate} full />
      </div>
      {(ev.length > 0 || l.coins.length > 0) && (
        <p className="flex flex-wrap gap-x-3 gap-y-1 text-xs">
          {l.coins.slice(0, 5).map((c) => (
            <a key={c} href={coinHref(c)} className="num font-mono">
              coin {short(c)}
            </a>
          ))}
          {l.coinsCount > 5 && <span className="text-muted">+{l.coinsCount - 5} coins</span>}
          {ev.map((e) => (
            <a key={e.href} href={e.href} target="_blank" rel="noreferrer" className="num font-mono">
              {e.label}
            </a>
          ))}
        </p>
      )}
    </li>
  )
}

/** The links between two wallets, strongest first (as the page orders them). */
export function PairProof({ links, from }: { links: Link[]; from?: string }) {
  return (
    <ul data-testid="pair-proof" className="flex flex-col">
      {links.map((l, i) => (
        <LinkProof key={`${l.a}${l.b}${l.type}${l.via ?? ''}${i}`} l={l} from={from} />
      ))}
    </ul>
  )
}

/** A money path left to right (wrapping on a phone): each wallet, each transfer's amount on its arrow, a wall
 * where the path the brain followed ends. Wallets the page is about are marked. */
export function MoneyPath({ hops, here = [] }: { hops: PathHop[]; here?: string[] }) {
  return (
    <div className="flex flex-col gap-1">
      <ol data-testid="path" className="flex flex-wrap items-center gap-x-1 gap-y-2 text-xs" aria-label="The transfers, in order">
        {hops.map((h, i) => {
          const amount = hopAmount(h)
          const first = i === 0 || hops[i - 1].to !== h.from
          return (
            <li key={`${i}${h.tx ?? ''}${h.from}${h.to}`} className="flex flex-wrap items-center gap-x-1 gap-y-1">
              {first && <Stop a={h.from} here={here.includes(h.from)} />}
              <span className="flex flex-col items-center px-0.5 text-[0.7rem] leading-tight text-muted" aria-label={amount ? `sent ${amount} to` : 'sent to'}>
                <span className="num font-mono whitespace-nowrap">{amount ?? ''}</span>
                <svg width="34" height="8" aria-hidden="true">
                  <line x1="1" x2="28" y1="4" y2="4" stroke="var(--fx-paper)" strokeWidth="1.6" />
                  <path d="M27 1 32 4 27 7" fill="none" stroke="var(--fx-paper)" strokeWidth="1.6" strokeLinejoin="round" />
                </svg>
              </span>
              <Stop a={h.to} here={here.includes(h.to)} />
              {i === hops.length - 1 && (
                <span className="ml-1 flex items-center gap-1 text-[0.7rem] text-muted" data-testid="path-end">
                  <svg width="8" height="18" aria-hidden="true">
                    <rect x="1" y="1" width="6" height="16" rx="1" fill="none" stroke="var(--c-text-2)" strokeWidth="1.2" />
                    <path d="M1 6l6-4M1 11l6-4M1 16l6-4" stroke="var(--c-text-2)" strokeWidth="1" />
                  </svg>
                  traced no further
                </span>
              )}
            </li>
          )
        })}
      </ol>
      <p className="sr-only">
        {hops.map((h, i) => (
          <Fragment key={i}>
            {short(h.from)} sent {hopAmount(h) ?? 'an amount of unknown unit'} to {short(h.to)}.{' '}
          </Fragment>
        ))}
      </p>
    </div>
  )
}

function Stop({ a, here }: { a: string; here: boolean }) {
  return (
    <a href={walletHref(a)} title={a} className={`num rounded-[3px] border px-1.5 py-0.5 font-mono text-xs ${here ? 'border-ink font-medium' : 'border-line'}`}>
      {short(a)}
    </a>
  )
}
