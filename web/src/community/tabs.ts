// The Holders view's sections, each with its own address: #/holders/vote
// (the default, also #/holders), /stake, /stakers, /badge, /results, /roadmap, /about,
// and #/community/… as the alias. An optional last part names a section
// inside the tab to scroll to (#/holders/about/disclosures).
import { useEffect, useState } from 'react'
import { HAS_BADGE } from './site.ts'

export type TabId = 'vote' | 'stake' | 'stakers' | 'badge' | 'results' | 'roadmap' | 'about'

const ALL: { id: TabId; label: string }[] = [
  { id: 'vote', label: 'Vote' },
  { id: 'stake', label: 'Stake' },
  { id: 'stakers', label: 'Stakers' },
  { id: 'badge', label: 'Founder Badge' },
  { id: 'results', label: 'Results' },
  { id: 'roadmap', label: 'Roadmap' },
  { id: 'about', label: 'About' },
]
/** The badge's only where there is one. */
export const TABS = ALL.filter((t) => t.id !== 'badge' || HAS_BADGE)

export type HolderTab = { tab: TabId; section: string | null }

/** The tab and section a hash names; anything else is the Vote tab. */
export function parseTab(hash: string): HolderTab {
  const parts = hash.replace(/^#\/?/, '').split('/')
  if (parts[0] !== 'holders' && parts[0] !== 'community') return { tab: 'vote', section: null }
  const tab = TABS.find((t) => t.id === parts[1])?.id ?? 'vote'
  const section = tab === parts[1] && parts[2] && /^[a-z-]{1,40}$/.test(parts[2]) ? parts[2] : null
  return { tab, section }
}

export const tabHref = (tab: TabId, section?: string) => `#/holders/${tab}${section ? `/${section}` : ''}`

/** The tab in the address bar, following it as it changes; a named section
 * is scrolled into view once the tab has drawn it. */
export function useHolderTab(): HolderTab {
  const [t, setT] = useState(() => parseTab(location.hash))
  useEffect(() => {
    const on = () => setT(parseTab(location.hash))
    addEventListener('hashchange', on)
    return () => removeEventListener('hashchange', on)
  }, [])
  useEffect(() => {
    if (!t.section) return
    let tries = 0
    const id = setInterval(() => {
      const el = document.querySelector(`[data-section="${t.section}"]`)
      if (el || ++tries > 20) {
        clearInterval(id)
        el?.scrollIntoView({ block: 'start' })
      }
    }, 50)
    return () => clearInterval(id)
  }, [t.tab, t.section])
  return t
}
