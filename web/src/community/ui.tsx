// Shared pieces of the Community view. Bars follow the dataviz rules: one hue
// (the chart blue) on a lighter step of the same ramp, thin and fully rounded,
// values in text tokens beside them, a tooltip on hover and keyboard focus
// that repeats what the row already says.
import type { ReactNode } from 'react'
import { explorer, short, type Network } from './community.ts'

const button = 'inline-flex items-center justify-center gap-1.5 rounded-[3px] border px-3 py-1.5 text-sm transition-[transform,background-color,color] active:translate-y-px disabled:cursor-not-allowed disabled:opacity-50'
export const plain = `${button} border-line bg-card hover:bg-surface`
export const primary = `${button} border-transparent bg-ink text-bg hover:opacity-90`
export const input = 'w-full min-w-0 rounded-[3px] border border-line bg-bg px-2.5 py-1.5 text-sm'

export function Card({ title, note, aside, children, className = '', label }: { title: string; note?: ReactNode; aside?: ReactNode; children: ReactNode; className?: string; label?: string }) {
  return (
    <section aria-label={label ?? title} className={`flex min-w-0 flex-col gap-4 rounded-[4px] border border-line bg-card p-5 ${className}`}>
      <div className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2">
        <div className="min-w-0">
          <h2 className="text-base font-medium">{title}</h2>
          {note && <p className="mt-0.5 max-w-[72ch] text-sm text-muted">{note}</p>}
        </div>
        {aside}
      </div>
      {children}
    </section>
  )
}

export function NetworkChip({ network }: { network: Network }) {
  const main = network === 'mainnet'
  return (
    <span data-network={network} className="inline-flex items-center gap-2 rounded-[3px] border-2 px-2.5 py-1 text-sm font-semibold tracking-widest" style={{ borderColor: main ? 'var(--p-ink)' : 'var(--st-warning)' }}>
      {network.toUpperCase()}
      <span className="text-xs font-normal tracking-normal text-muted">{main ? 'real tokens' : 'test tokens'}</span>
    </span>
  )
}

/** A share of a whole as a thin bar, with a tooltip (hover and focus) that
 * repeats the row's figures. */
export function ShareBar({ value, label, tip }: { value: number; label: string; tip: string }) {
  const pct = `${Math.min(100, Math.max(0, value * 100))}%`
  return (
    <div className="group relative py-1.5 outline-none" tabIndex={0} role="meter" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(value * 100)} aria-valuetext={tip}>
      <div className="h-2 w-full rounded-full" style={{ background: 'var(--c-track)' }}>
        {value > 0 && <div className="h-2 rounded-full transition-[width] duration-500 group-hover:brightness-110" style={{ width: pct, minWidth: 8, background: 'var(--c-s1)' }} />}
      </div>
      <span role="tooltip" className="pointer-events-none absolute bottom-full left-0 z-10 mb-1 hidden whitespace-nowrap rounded-[3px] border border-line bg-card px-2 py-1 text-xs shadow-sm group-hover:block group-focus-visible:block">
        {tip}
      </span>
    </div>
  )
}

/** The quorum: a meter toward what's needed (track and fill one ramp). */
export function QuorumMeter({ fill, label }: { fill: number; label: string }) {
  return (
    <div className="relative h-2.5 w-full rounded-full" style={{ background: 'var(--c-track)' }} role="meter" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(fill * 100)}>
      <div className="h-2.5 rounded-full transition-[width] duration-500" style={{ width: `${Math.min(100, fill * 100)}%`, background: 'var(--c-s1)' }} />
    </div>
  )
}

/** An address shortened, linked to Solana Explorer, full form on hover. */
export function AddressLink({ address, network, kind = 'address', full = false }: { address: string; network: Network; kind?: 'address' | 'tx'; full?: boolean }) {
  return (
    <a href={explorer(kind, address, network)} target="_blank" rel="noreferrer" className={`num font-mono text-xs ${full ? 'break-all' : ''}`} title={address}>
      {full ? address : short(address)}
    </a>
  )
}

export function Check({ className = 'h-4 w-4' }: { className?: string }) {
  return (
    <svg viewBox="0 0 16 16" className={`shrink-0 ${className}`} fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M3.5 8.5l3 3 6-7" />
    </svg>
  )
}

/** A small label: "Agenda item", "Holder question". */
export function Tag({ children, strong = false }: { children: ReactNode; strong?: boolean }) {
  return <span className={`inline-block whitespace-nowrap rounded-[3px] border px-1.5 py-0.5 text-xs leading-4 ${strong ? 'border-ink text-ink' : 'border-line text-muted'}`}>{children}</span>
}
