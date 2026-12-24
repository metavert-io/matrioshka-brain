// The footer's links: for developers (navModel.ts's footerLinks: the
// Developers pages and Proof of Foresight's, since they left the top menu on
// 12-21) on every page, and the legal links while community voting is on
// (Metavert's Terms of Service and Privacy Policy). App.tsx hooks each in
// with one line.
import { Fragment } from 'react'
import type { Route } from '../route'
import { footerLinks } from './navModel'
import { PRIVACY_URL, TERMS_URL } from './terms'
import type { CommunityState } from './landing'

/** Two groups, each a heading that links to its first page, then its other pages. */
export function DeveloperLinks({ route }: { route: Route }) {
  return (
    <nav aria-label="For developers" data-k="footer-dev" className="mx-auto grid max-w-[1360px] items-baseline gap-x-6 gap-y-1.5 px-6 pt-5 text-sm sm:grid-cols-[max-content_minmax(0,1fr)]">
      {footerLinks(route).map((g, i) => (
        <Fragment key={g.label}>
          <a href={g.href} aria-current={g.on ? 'page' : undefined} className={`font-medium ${g.on ? 'underline' : ''} ${i > 0 ? 'mt-2 sm:mt-0' : ''}`} style={{ color: 'var(--p-ink)' }}>
            {g.label}
          </a>
          <ul aria-label={g.label} className="flex flex-wrap gap-x-4 gap-y-1">
            {g.links.map((l) => (
              <li key={l.href}>
                <a href={l.href} aria-current={l.on ? 'page' : undefined} className={l.on ? 'underline' : undefined}>
                  {l.label}
                </a>
              </li>
            ))}
          </ul>
        </Fragment>
      ))}
    </nav>
  )
}

export function LegalLinks({ community }: { community: CommunityState }) {
  if (community !== 'on') return null
  return (
    <nav aria-label="Legal" className="flex items-center gap-4" data-k="legal">
      <a href={TERMS_URL} target="_blank" rel="noreferrer">
        Terms of Service
      </a>
      <a href={PRIVACY_URL} target="_blank" rel="noreferrer">
        Privacy Policy
      </a>
    </nav>
  )
}
