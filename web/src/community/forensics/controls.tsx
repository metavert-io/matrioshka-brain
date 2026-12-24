// Small controls the section's pictures share: a segmented choice (one of a
// few), a layer toggle (on or off), "Show as table" (every picture's table
// view), and a chip that opens a group's page.
import { useState, type ReactNode } from 'react'
import { claimLabel, groupHref, isGroupId, plural, type Group } from './forensics'
import { lineStyle, type TimeScale } from './graph'
import { LineKey } from './vocab'

export function Segmented<T extends string>({ label, value, options, onChange, testId }: { label: string; value: T; options: { v: T; label: string; disabled?: boolean }[]; onChange: (v: T) => void; testId?: string }) {
  return (
    <div role="radiogroup" aria-label={label} data-testid={testId} className="inline-flex max-w-full overflow-hidden rounded-[3px] border border-line text-xs">
      {options.map((o) => (
        <button
          key={o.v}
          type="button"
          role="radio"
          aria-checked={value === o.v}
          disabled={o.disabled}
          onClick={() => onChange(o.v)}
          className={`border-l border-line px-2.5 py-1 first:border-l-0 disabled:cursor-not-allowed disabled:opacity-50 ${value === o.v ? 'bg-surface font-medium text-ink' : 'text-muted hover:bg-surface'}`}
        >
          {o.label}
        </button>
      ))}
    </div>
  )
}

export function Toggle({ on, onChange, children, disabled = false, layer, title }: { on: boolean; onChange: (on: boolean) => void; children: ReactNode; disabled?: boolean; layer?: string; title?: string }) {
  return (
    <button
      type="button"
      aria-pressed={on}
      disabled={disabled}
      data-layer={layer}
      title={title}
      onClick={() => onChange(!on)}
      className={`inline-flex items-center gap-1.5 rounded-[3px] border px-2 py-1 text-xs disabled:cursor-not-allowed disabled:opacity-50 ${on ? 'border-ink text-ink' : 'border-line text-muted hover:bg-surface'}`}
    >
      <svg width="10" height="10" aria-hidden="true" className="shrink-0">
        <rect x="0.75" y="0.75" width="8.5" height="8.5" rx="2" fill={on ? 'var(--p-ink)' : 'none'} stroke={on ? 'var(--p-ink)' : 'var(--c-text-2)'} strokeWidth="1.5" />
        {on && <path d="M2.6 5.2 4.3 6.8 7.4 3.4" fill="none" stroke="var(--p-bg)" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />}
      </svg>
      {children}
    </button>
  )
}

/** "Show as table": the picture's numbers as a table, folded until asked for. */
export function ShowTable({ children, label = 'Show as table', testId }: { children: ReactNode; label?: string; testId?: string }) {
  const [open, setOpen] = useState(false)
  return (
    <div className="flex flex-col gap-2">
      <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="self-start text-xs text-muted underline underline-offset-2 hover:text-ink" data-testid={testId ? `${testId}-toggle` : undefined}>
        {open ? 'Hide the table' : label}
      </button>
      {open && <div data-testid={testId}>{children}</div>}
    </div>
  )
}

/** A group as a chip: its line, what joins it, its size; opens its page. */
export function GroupChip({ g }: { g: Group }) {
  const style = g.kind === 'ownership' ? 'paper' : lineStyle({ channel: 'coordination', tier: 'behaviour', internal: g.internal, unvalidated: g.unvalidated })
  const body = (
    <>
      <LineKey style={style} width={16} />
      <span>{g.kind === 'ownership' ? 'Paper trail' : 'Moving together'}</span>
      <span className="text-muted">· {plural(g.size, 'wallet')}</span>
      {g.internal ? <span className="text-muted">· only you see this</span> : g.unvalidated ? <span className="text-muted">· not yet validated</span> : null}
    </>
  )
  const cls = 'inline-flex items-center gap-1.5 rounded-[3px] border border-line px-2 py-1 text-xs'
  return isGroupId(g.id) ? (
    <a href={groupHref(g.id)} data-group={g.id} data-kind={g.kind} className={`${cls} hover:bg-surface`} title={`${claimLabel(g.kind)}: open the group`}>
      {body}
    </a>
  ) : (
    <span data-group={g.id} data-kind={g.kind} className={cls}>
      {body}
    </span>
  )
}

/** A simple table (the pictures' table views). */
export function MiniTable({ head, rows, right = [], caption }: { head: string[]; rows: ReactNode[][]; right?: number[]; caption?: string }) {
  return (
    <div className="scroll-x overflow-x-auto">
      <table className="w-full min-w-[30rem] text-xs">
        {caption && <caption className="pb-1 text-left text-muted">{caption}</caption>}
        <thead className="text-left text-muted">
          <tr>
            {head.map((h, i) => (
              <th key={h} scope="col" className={`py-1 pr-3 font-normal ${right.includes(i) ? 'text-right' : ''}`}>
                {h}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((r, i) => (
            <tr key={i} className="border-t border-line/60 align-top">
              {r.map((c, j) => (
                <td key={j} className={`py-1 pr-3 ${right.includes(j) ? 'num text-right' : ''}`}>
                  {c}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  )
}

/** The part of a time axis before graduation (the bonding curve's last minutes), shaded and named under the plot: a
 * trade there is placed left of 0, never dropped or moved to 0. Nothing when the axis starts at 0. */
export function CurveBand({ scale, y0, y1 }: { scale: TimeScale; y0: number; y1: number }) {
  if (scale.domain[0] >= 0) return null
  const x0 = scale.x(scale.domain[0])
  const x1 = scale.x(0)
  return (
    <g aria-hidden="true" data-part="before-graduation">
      <rect x={x0} y={y0} width={Math.max(0, x1 - x0)} height={Math.max(0, y1 - y0)} fill="var(--p-surface)" />
      <text x={(x0 + x1) / 2} y={y1 + 11} textAnchor="middle" fontSize="9.5" fill="var(--c-text-2)">
        {x1 - x0 > 96 ? 'before graduation' : 'curve'}
      </text>
    </g>
  )
}
