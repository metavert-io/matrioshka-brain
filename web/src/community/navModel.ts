// The community edition's nav, as data: seven entries. Brain Cam, Holders,
// Check a coin, Narratives and Wallet Forensics first (Narratives its own
// entry, not buried in Markets; Wallet Forensics its own section), then two menus: Markets (with the watchlist, the
// Telegram bot's link page and the strategy lab while the edition is on);
// Inside the brain (Proofs and the called-it record among its pages, the
// owner's pages under their own heading: Live, API usage, Ask insights,
// Shares and alerts, Narrative tags). With community voting off (the brain
// says so) the first five are left out. The owner's Chat page (#/chat) is no
// longer in the menu: Ask the Brain took its place for everyone. Drawn by
// Nav.tsx.
//
// Developers isn't in the top menu (a simpler menu, room for Wallet Forensics): its pages (developers/developers.ts) and Proof of
// Foresight's four parts (developers/pof/routes.ts) are the footer's links
// (footerLinks below, drawn by Footer.tsx), at the same addresses.
import type { Route } from '../route'
import type { CommunityState } from './landing'
import { HAS_TOKEN } from './site.ts'
import { DEV_PAGES, devHref, ownerHref, type DevPage } from './developers/developers.ts'
import { POF_DOCS, pofHref, type PofDoc } from './developers/pof/routes.ts'

export type NavLink = { label: string; href: string; on: boolean }
export type NavMenu = { label: string; on: boolean; items: (NavLink | { heading: string })[] }
export type NavEntry = NavLink | NavMenu

export const isMenu = (e: NavEntry): e is NavMenu => 'items' in e
export const isLink = (e: NavLink | { heading: string }): e is NavLink => 'href' in e

/** `token`: whether there is a community token (site.ts); without one there are no holders. */
export function navModel(route: Route, state: CommunityState, token: boolean = HAS_TOKEN): NavEntry[] {
  const v = route.view
  const link = (label: string, href: string, on: boolean): NavLink => ({ label, href, on })
  const menu = (label: string, items: NavMenu['items']): NavMenu => ({ label, items, on: items.some((i) => isLink(i) && i.on) })
  return [
    ...(state === 'off'
      ? []
      : [link('Brain Cam', '#/braincam', v === 'braincam'), ...(token ? [link('Holders', '#/holders', v === 'community')] : []), link('Check a coin', '#/check', v === 'check'), link('Narratives', '#/narratives', v === 'narratives'), link('Wallet Forensics', '#/forensics', v === 'forensics')]),
    menu('Markets', [
      link('Pools', '#/markets', v === 'markets' || v === 'asset'),
      link('New coins', '#/discover', v === 'discover'),
      ...(state === 'off' ? [] : [link('Watchlist', '#/watch', v === 'watch'), link('Telegram bot', '#/telegram', v === 'telegram'), link('Strategy lab', '#/strategy', v === 'strategy')]),
    ]),
    menu('Inside the brain', [
      link('Overview', '#/', v === 'system'),
      link('Agenda', '#/agenda', v === 'agenda' || v === 'memo'),
      link('Opportunities', '#/opportunities', v === 'opportunities'),
      link('Lab', '#/lab', v === 'lab'),
      link('Paper trades', '#/execution', v === 'execution'),
      link('Proofs', '#/proofs', v === 'proofs'),
      ...(state === 'off' ? [] : [link('Track record', '#/record', v === 'record')]),
      { heading: 'Owner' },
      link('Live', '#/live', v === 'live'),
      link('API usage', ownerHref('api-usage'), v === 'owner' && route.page === 'api-usage'),
      link('Ask insights', ownerHref('ask-insights'), v === 'owner' && route.page === 'ask-insights'),
      link('Shares and alerts', ownerHref('shares'), v === 'owner' && route.page === 'shares'),
      link('Narrative tags', ownerHref('tags'), v === 'owner' && route.page === 'tags'),
    ]),
  ]
}

export type FooterGroup = { label: string; href: string; on: boolean; links: NavLink[] }

/** The footer's links for developers, whether or not community voting is on
 * (as the menu was): the Developers section and Proof of Foresight, each a
 * heading that links to its first page (the overview; the introduction),
 * then its other pages. */
export function footerLinks(route: Route): FooterGroup[] {
  const dev = (id: DevPage) => route.view === 'developers' && route.page === id
  const pof = (id: PofDoc) => route.view === 'pof' && route.doc === id
  return [
    {
      label: 'Developers',
      href: devHref('overview'),
      on: dev('overview'),
      links: DEV_PAGES.filter((p) => p.id !== 'overview').map((p) => ({ label: p.label, href: devHref(p.id), on: dev(p.id) })),
    },
    {
      label: 'Proof of Foresight',
      href: pofHref('intro'),
      on: pof('intro'),
      links: POF_DOCS.filter((d) => d.id !== 'intro').map((d) => ({ label: d.label, href: pofHref(d.id), on: pof(d.id) })),
    },
  ]
}

/** The menu holding a page's link, by the link's label (for tests and the
 * current-page marker). */
export function menuOf(entries: NavEntry[], label: string): string | null {
  for (const e of entries) if (isMenu(e) && e.items.some((i) => isLink(i) && i.label === label)) return e.label
  return null
}
