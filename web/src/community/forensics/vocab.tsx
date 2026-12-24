// Wallet Forensics' visual vocabulary, the same on every page, map, row and
// drawer: an icon per kind of evidence (a family), strength as one to three
// bars, the error rate as a badge (measured, or "not yet measured"), and the
// line a link draws: a paper trail solid teal, signed together a double teal
// line, moving together dashed violet, moving together shown to holders
// before it is validated dashed grey ("Not yet validated"), and what only the
// owner sees dotted violet ("Only you see this": not public, which can be
// validated but unpublished). Wallets on the maps are coloured by role:
// bought and held (blue), sold in the window (orange), any other role (grey);
// a ring marks a wallet left out of the behaviour tests, a dot inside the
// coin's creator. The legend says "coordination, not ownership" once per page.
//
// Colours (the dataviz skill's reference palette, run through its validator,
// 2026-12-22): the roles' blue and orange pass all-pairs in both modes (the
// bubbles' palette; a third role colour would need aqua, which the paper
// trail keeps); the channels' teal and violet pass as a pair in both modes
// (light surface #ffffff, dark card #1e1e1e). Teal sits under 3:1 on white,
// so every map has its legend and a table; lines carry a dash pattern
// besides their colour, so no channel is told by colour alone.
import type { ReactNode } from 'react'
import { errorShort, familyLabel, ROLE_CLASS_LABELS, type ErrorRate, type RoleClass, type Strength } from './forensics'
import { COORDINATION_NOTE, LINE_LABEL, lineLabel, lineStrokes, ROLE_FILL, type LineStyle } from './graph'

/** The section's colour tokens (fork code keeps them here, not in the site's stylesheet). */
const FX_CSS = `:root{--fx-paper:#00b894;--fx-coord:#6a4ce2;--fx-unval:var(--c-text-2);--fx-held:var(--c-s1);--fx-sold:var(--c-s2);--fx-other:var(--c-other);--fx-paper-wash:rgba(0,184,148,0.10);--fx-coord-wash:rgba(106,76,226,0.05);--fx-k1:#257de0;--fx-k2:#f47230;--fx-k3:#00b894;--fx-k4:#f2a600;--fx-k5:#ee7fac;--fx-k6:#008a17;--fx-k7:#6a4ce2;--fx-k8:#ec4647;--fx-rest:#7f8ea3;--fx-lone:#dcdfe4}
@media (prefers-color-scheme: dark){:root{--fx-paper:#00a888;--fx-coord:#9887ef;--fx-paper-wash:rgba(0,168,136,0.14);--fx-coord-wash:rgba(152,135,239,0.07);--fx-k1:#338ced;--fx-k2:#e76624;--fx-k3:#00a888;--fx-k4:#d28e05;--fx-k5:#e24d8b;--fx-k6:#0aac23;--fx-k7:#9887ef;--fx-k8:#eb6263;--fx-rest:#7d8a9c;--fx-lone:#3a3d42}}`

export function VizStyle() {
  return <style>{FX_CSS}</style>
}


// ---- icons ----

const ICONS: Record<string, ReactNode> = {
  funding: <path d="M8 2v7M5 6.2 8 9l3-2.8M3 11v2.2h10V11" />,
  transfer: <path d="M3 5h9.5M9.8 2.3 12.5 5 9.8 7.7M13 11H3.5M6.2 8.3 3.5 11l2.7 2.7" />,
  co_signed: <path d="M3 13l.8-3.2 6.9-6.9 2.4 2.4-6.9 6.9L3 13zM9.3 4.3l2.4 2.4M3 14.5h10" />,
  alt_authority: (
    <>
      <circle cx="5" cy="8" r="2.6" />
      <path d="M7.6 8H14M12.2 8v2.6M10.2 8v1.8" />
    </>
  ),
  consolidated: <path d="M2 3h12L9.5 8v5l-3-1.6V8L2 3z" />,
  deposit: <path d="M2 6.2 8 2.6l6 3.6M3.4 6.6v5.6M6.5 6.6v5.6M9.5 6.6v5.6M12.6 6.6v5.6M2 13.6h12" />,
  timing: (
    <>
      <circle cx="8" cy="8" r="5.8" />
      <path d="M8 4.6V8l2.4 1.6" />
    </>
  ),
  settings: (
    <>
      <path d="M2.5 4.5h11M2.5 8h11M2.5 11.5h11" />
      <circle cx="6" cy="4.5" r="1.5" fill="var(--c-surface)" />
      <circle cx="10.5" cy="8" r="1.5" fill="var(--c-surface)" />
      <circle cx="5" cy="11.5" r="1.5" fill="var(--c-surface)" />
    </>
  ),
  holdings: <path d="M2 13.5h12M3.8 13.5V6.5h3v7M9.2 13.5V6.5h3v7" />,
  overlap: (
    <>
      <circle cx="6" cy="8" r="4" />
      <circle cx="10" cy="8" r="4" />
    </>
  ),
  playbook: <path d="M6 4h8M6 8h8M6 12h8M2.5 4h.8M2.5 8h.8M2.5 12h.8" />,
  price: <path d="M2 5.5h12M2 12.5l3-4 3 2.5 3-4.5 3 3" />,
  lifecycle: (
    <>
      <path d="M2.8 3.8v8.4L8 8 2.8 3.8z" />
      <rect x="9.6" y="4" width="4" height="8" rx="0.6" />
    </>
  ),
  rhythm: <path d="M1.5 8h2.8l1.8-4.8 3 9.6 1.8-4.8h3.6" />,
}

/** An evidence family's icon, named for a screen reader (`decorative` beside its own name). */
export function FamilyIcon({ family, size = 14, decorative = false }: { family: string; size?: number; decorative?: boolean }) {
  const name = familyLabel(family)
  return (
    <svg viewBox="0 0 16 16" width={size} height={size} {...(decorative ? { 'aria-hidden': true } : { role: 'img', 'aria-label': name })} data-family={family} className="shrink-0" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" strokeLinejoin="round">
      {!decorative && <title>{name}</title>}
      {ICONS[family] ?? (
        <>
          <circle cx="8" cy="8" r="5.5" />
          <circle cx="8" cy="8" r="1.4" fill="currentColor" />
        </>
      )}
    </svg>
  )
}

/** A row of family icons (each once). */
export function FamilyIcons({ families, size = 14 }: { families: string[]; size?: number }) {
  const unique = families.filter((f, i) => f && families.indexOf(f) === i)
  return (
    <span className="inline-flex items-center gap-1 text-muted" data-testid="family-icons">
      {unique.map((f) => (
        <FamilyIcon key={f} family={f} size={size} />
      ))}
    </span>
  )
}

// ---- strength and error ----

const FILLED: Record<Strength, number> = { strong: 3, moderate: 2, weak: 1 }

/** Strength as one to three rising bars, with its word for a screen reader (and beside it when `word`). */
export function StrengthBars({ strength, word = false }: { strength: Strength; word?: boolean }) {
  const n = FILLED[strength]
  return (
    <span className="inline-flex items-center gap-1 text-xs text-muted" data-strength={strength}>
      <svg viewBox="0 0 13 11" width="13" height="11" role="img" aria-label={`${strength} link`} className="shrink-0">
        <title>{`Strength: ${strength}`}</title>
        {[0, 1, 2].map((i) => (
          <rect key={i} x={i * 4.5} y={10 - (4 + i * 3)} width="3" height={4 + i * 3} rx="0.8" fill={i < n ? 'var(--p-ink)' : 'var(--p-line)'} />
        ))}
      </svg>
      {word && <span>{strength}</span>}
    </span>
  )
}

/** The measured error rate as a badge ("5% wrong", "not yet measured"); `full` gives the brain's own words. */
export function ErrorBadge({ rate, full = false }: { rate: ErrorRate; full?: boolean }) {
  const measured = rate.value != null
  return (
    <span data-testid="error-badge" data-measured={measured ? 'yes' : 'no'} title={rate.words} className="inline-flex items-center gap-1 whitespace-nowrap rounded-[3px] border border-line px-1.5 py-0.5 text-xs leading-4 text-muted">
      <svg viewBox="0 0 12 12" width="11" height="11" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.3" strokeLinecap="round">
        <path d="M2 9a4 4 0 1 1 8 0" />
        <path d={measured ? 'M6 9 8.2 5.6' : 'M6 9V5.4'} />
      </svg>
      {full ? `Error rate: ${rate.words}` : errorShort(rate)}
    </span>
  )
}

// ---- lines ----

/** A short sample of a line, as the legend and the chips show it. */
export function LineKey({ style, width = 22 }: { style: LineStyle; width?: number }) {
  return (
    <svg width={width} height="10" aria-hidden="true" className="shrink-0">
      {lineStrokes(style, 2).map((s, i) => (
        <line key={i} x1="1" x2={width - 1} y1="5" y2="5" {...s} strokeLinecap="butt" />
      ))}
    </svg>
  )
}

/** A link's channel as a chip: its line and its name (a link not yet validated, or only the owner's, is still moving
 * together: its line and its tag say the rest). */
export function LineChip({ style }: { style: LineStyle }) {
  return (
    <span className="inline-flex items-center gap-1.5 whitespace-nowrap text-xs text-muted" data-line={style}>
      <LineKey style={style} width={18} />
      {lineLabel(style)}
    </span>
  )
}

// ---- tags ----

/** A coordination finding shown to holders before its type is validated. */
export function UnvalidatedTag() {
  return (
    <span data-testid="unvalidated-tag" className="inline-block whitespace-nowrap rounded-[3px] border border-dashed px-1.5 py-0.5 text-xs leading-4 text-muted" style={{ borderColor: 'var(--fx-unval)' }}>
      Not yet validated
    </span>
  )
}

/** What only the owner sees: not public (not validated yet, or validated while the site keeps such links to itself). */
export function InternalTag() {
  return (
    <span data-testid="internal-tag" title="Not shown publicly" className="inline-block whitespace-nowrap rounded-[3px] border border-dotted px-1.5 py-0.5 text-xs leading-4 text-muted" style={{ borderColor: 'var(--fx-coord)' }}>
      {LINE_LABEL.internal}
    </span>
  )
}

/** The tag a finding carries, if any (the owner's internal mark wins). */
export function Marks({ internal, unvalidated }: { internal: boolean; unvalidated: boolean }) {
  if (internal) return <InternalTag />
  if (unvalidated) return <UnvalidatedTag />
  return null
}

// ---- legends ----


/** The lines' legend: the channels (and "only you see this" or "not yet validated" when the page shows any), and the
 * note. */
export function ChannelLegend({ unvalidated = false, internal = false, note = true, children }: { unvalidated?: boolean; internal?: boolean; note?: boolean; children?: ReactNode }) {
  const styles: LineStyle[] = ['paper', 'signed', 'coord', ...(internal ? (['internal'] as LineStyle[]) : []), ...(unvalidated ? (['unvalidated'] as LineStyle[]) : [])]
  return (
    <div className="flex flex-col gap-1" data-testid="channel-legend">
      <ul className="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-muted">
        {styles.map((s) => (
          <li key={s} className="flex items-center gap-1.5" data-line={s}>
            <LineKey style={s} />
            <span>{LINE_LABEL[s]}</span>
          </li>
        ))}
        {children}
      </ul>
      {note && (
        <p className="text-xs text-muted" data-testid="forensics-not-ownership">
          {COORDINATION_NOTE}
        </p>
      )}
    </div>
  )
}

/** A bubble's key: filled in its colour, or with the left-out ring, or the creator's dot. */
export function BubbleKey({ fill, ring = false, dot = false }: { fill: string; ring?: boolean; dot?: boolean }) {
  return (
    <svg width="14" height="14" aria-hidden="true" className="shrink-0">
      <circle cx="7" cy="7" r={ring ? 3.6 : 5} fill={fill} />
      {ring && <circle cx="7" cy="7" r="5.8" fill="none" stroke="var(--c-text-2)" strokeWidth="1.2" />}
      {dot && <circle cx="7" cy="7" r="1.6" fill="var(--c-surface)" />}
    </svg>
  )
}

/** The roles' legend: the three colours (with how many of each), the left-out ring and the creator's dot. */
export function RoleLegend({ counts, ring = true, creator = true, size }: { counts?: Partial<Record<RoleClass, number>>; ring?: boolean; creator?: boolean; size?: string }) {
  const classes: RoleClass[] = ['held', 'sold', 'other']
  return (
    <ul className="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-muted" data-testid="role-legend">
      {classes.map((c) => (
        <li key={c} className="flex items-center gap-1.5" data-role-class={c}>
          <BubbleKey fill={ROLE_FILL[c]} />
          <span>
            {ROLE_CLASS_LABELS[c]}
            {counts && counts[c] != null ? ` · ${counts[c]}` : ''}
          </span>
        </li>
      ))}
      {ring && (
        <li className="flex items-center gap-1.5">
          <BubbleKey fill="var(--fx-other)" ring />
          <span>Left out of the behaviour tests</span>
        </li>
      )}
      {creator && (
        <li className="flex items-center gap-1.5">
          <BubbleKey fill="var(--fx-other)" dot />
          <span>The coin’s creator</span>
        </li>
      )}
      {size && <li>{size}</li>}
    </ul>
  )
}
