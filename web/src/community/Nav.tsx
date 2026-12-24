// The community edition's nav (navModel.ts says what is in it): links and two
// menus. A menu opens on a click (or Enter, Space or Down), closes on Escape
// (back to its button), a click elsewhere or a new page; the menu holding the
// current page is marked like a current link, and its own link carries
// aria-current. A plain disclosure: its links are ordinary links in a list.
import { useEffect, useId, useLayoutEffect, useRef, useState } from 'react'
import type { Route } from '../route'
import type { CommunityState } from './landing'
import { isLink, isMenu, navModel, type NavLink, type NavMenu } from './navModel'

const linkClass = (on: boolean) => `pb-1 no-underline ${on ? 'border-b-2 border-accent font-medium text-ink' : 'text-muted hover:text-ink'}`
// The app's links are accent-coloured (index.css's global rule wins over the
// classes above), so a menu's button is too, to sit with the links beside it.
const buttonClass = (on: boolean) => `pb-1 ${on ? 'border-b-2 border-accent font-medium text-accent' : 'text-accent hover:underline'}`

export function Nav({ route, community }: { route: Route; community: CommunityState }) {
  const [open, setOpen] = useState<string | null>(null)
  const nav = useRef<HTMLElement>(null)
  useEffect(() => {
    if (!open) return
    const away = (e: PointerEvent) => {
      if (nav.current && !nav.current.contains(e.target as Node)) setOpen(null)
    }
    const page = () => setOpen(null)
    document.addEventListener('pointerdown', away)
    addEventListener('hashchange', page)
    return () => {
      document.removeEventListener('pointerdown', away)
      removeEventListener('hashchange', page)
    }
  }, [open])
  return (
    <nav ref={nav} aria-label="Views" className="order-last -mx-1 flex basis-full flex-wrap items-center gap-x-5 gap-y-2 px-1 text-sm whitespace-nowrap sm:order-none sm:ml-6 sm:basis-auto">
      {navModel(route, community).map((e) =>
        isMenu(e) ? (
          <Menu key={e.label} menu={e} open={open === e.label} onOpen={(o) => setOpen(o ? e.label : null)} />
        ) : (
          <a key={e.label} href={e.href} aria-current={e.on ? 'page' : undefined} className={linkClass(e.on)}>
            {e.label}
          </a>
        ),
      )}
    </nav>
  )
}

function Menu({ menu, open, onOpen }: { menu: NavMenu; open: boolean; onOpen: (o: boolean) => void }) {
  const id = useId()
  const button = useRef<HTMLButtonElement>(null)
  const list = useRef<HTMLUListElement>(null)
  const links = () => Array.from(list.current?.querySelectorAll('a') ?? [])
  // Kept inside the window: moved left by what would run past its right edge.
  useLayoutEffect(() => {
    const l = list.current
    if (!open || !l) return
    l.style.translate = ''
    const over = l.getBoundingClientRect().right - (document.documentElement.clientWidth - 8)
    if (over > 0) l.style.translate = `-${Math.ceil(over)}px 0`
  }, [open])
  return (
    <div
      className="relative"
      onKeyDown={(e) => {
        if (e.key === 'Escape' && open) {
          e.stopPropagation()
          onOpen(false)
          button.current?.focus()
        }
        if (open && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) {
          e.preventDefault()
          const all = links()
          const at = all.indexOf(document.activeElement as HTMLAnchorElement)
          const next = e.key === 'ArrowDown' ? (at + 1) % all.length : (at - 1 + all.length) % all.length
          all[next]?.focus()
        }
      }}
    >
      <button
        ref={button}
        type="button"
        aria-expanded={open}
        aria-controls={id}
        data-current={menu.on || undefined}
        onClick={() => onOpen(!open)}
        onKeyDown={(e) => {
          if (e.key === 'ArrowDown' && !open) {
            e.preventDefault()
            onOpen(true)
            requestAnimationFrame(() => links()[0]?.focus())
          }
        }}
        className={`inline-flex cursor-pointer items-center gap-1 underline-offset-[3px] ${buttonClass(menu.on)}`}
      >
        {menu.label}
        <svg viewBox="0 0 12 12" className={`h-3 w-3 transition-transform ${open ? 'rotate-180' : ''}`} aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">
          <path d="M2.5 4.5 6 8l3.5-3.5" />
        </svg>
      </button>
      {open && (
        <ul ref={list} id={id} aria-label={menu.label} className="absolute top-full left-0 z-40 mt-2 flex min-w-[12rem] flex-col rounded-[4px] border border-line bg-card py-1.5 shadow-xl">
          {menu.items.map((i, k) =>
            isLink(i) ? (
              <li key={i.label}>
                <Item link={i} onPick={() => onOpen(false)} />
              </li>
            ) : (
              <li key={`h${k}`} role="presentation" className="mt-1.5 border-t border-line px-3 pt-2 pb-0.5 text-xs text-muted">
                {i.heading}
              </li>
            ),
          )}
        </ul>
      )}
    </div>
  )
}

function Item({ link, onPick }: { link: NavLink; onPick: () => void }) {
  return (
    <a href={link.href} onClick={onPick} aria-current={link.on ? 'page' : undefined} className={`block px-3 py-1.5 no-underline hover:bg-surface ${link.on ? 'bg-surface font-medium' : ''}`}>
      {link.label}
    </a>
  )
}
