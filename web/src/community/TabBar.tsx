// The Holders view's tab bar: one link per tab (#/holders/<tab>), the open
// one marked with aria-current. On a phone it scrolls sideways rather than
// wrapping. The Vote tab says how long the open round has left.
import { useEffect, useRef } from 'react'
import { durationWords, type CommunityOn } from './community'
import { useNow } from './hooks'
import { TABS, tabHref, type TabId } from './tabs'

export function HolderTabs({ c, active, founder }: { c: CommunityOn; active: TabId; founder: number | null }) {
  const now = useNow(30_000)
  const nav = useRef<HTMLElement>(null)
  // Keep the open tab in view on a narrow screen.
  useEffect(() => {
    nav.current?.querySelector<HTMLElement>('[aria-current=page]')?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
  }, [active])
  const left = c.round ? Date.parse(c.round.closes_at) - now : 0
  const extra: Partial<Record<TabId, string>> = {
    vote: c.round && left > 0 ? `${durationWords(left / 1000)} left` : undefined,
    badge: founder ? `#${founder}` : undefined,
  }
  return (
    <nav ref={nav} aria-label="Holders sections" className="-mx-1 overflow-x-auto border-b border-line" data-k="tabs">
      <ul className="flex min-w-max gap-1 px-1">
        {TABS.map((t) => {
          const on = t.id === active
          return (
            <li key={t.id}>
              <a
                href={tabHref(t.id)}
                aria-current={on ? 'page' : undefined}
                data-tab={t.id}
                className={`-mb-px flex items-baseline gap-1.5 border-b-2 px-3 py-2.5 text-sm whitespace-nowrap no-underline hover:no-underline ${on ? 'border-ink font-medium text-ink' : 'border-transparent text-muted hover:text-ink'}`}
              >
                {t.label}
                {extra[t.id] && <span className="num text-xs font-normal text-muted">{extra[t.id]}</span>}
              </a>
            </li>
          )
        })}
      </ul>
    </nav>
  )
}
