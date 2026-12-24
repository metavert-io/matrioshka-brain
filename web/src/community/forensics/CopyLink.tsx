// "Copy link": every report, wallet, group and view has an address of its
// own; this puts it on the clipboard.
import { useState } from 'react'
import { settle } from './forensics'

export function CopyLink({ href }: { href: string }) {
  const [said, setSaid] = useState<string | null>(null)
  const link = new URL(href, location.href).href
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(link)
      setSaid('Copied')
    } catch {
      // No clipboard here: the address bar has the same link.
      settle(href)
      setSaid('It’s in the address bar')
    }
    setTimeout(() => setSaid(null), 2500)
  }
  return (
    <button type="button" data-testid="copy-link" data-href={href} onClick={() => void copy()} className="shrink-0 text-xs text-muted underline underline-offset-2 hover:text-ink">
      <span aria-live="polite">{said ?? 'Copy link'}</span>
    </button>
  )
}
