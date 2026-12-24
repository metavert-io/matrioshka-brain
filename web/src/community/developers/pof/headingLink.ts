// A link to a heading on the page being read ("On this page", a heading's own # link). When the address already
// names that heading, following the link fires no hashchange (and the hash is a route, not an element's id), so
// nothing would scroll: the click scrolls to the heading itself.
import type { MouseEvent } from 'react'

export function onHeadingLink(e: MouseEvent<HTMLAnchorElement>, id: string) {
  if (e.defaultPrevented || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return
  if (e.currentTarget.getAttribute('href') !== window.location.hash) return
  e.preventDefault()
  document.getElementById(`h-${id}`)?.scrollIntoView({ block: 'start' })
}
