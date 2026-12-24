// The drawer every Wallet Forensics page opens for a wallet or a link: a side
// panel on a wide screen, a sheet from the bottom on a phone. Not a browser
// dialog and not modal: the page stays usable behind it. It takes the focus
// when it opens (its heading), gives it back to what opened it when it
// closes, and closes on Escape or its Close button.
import { useEffect, useId, useRef, type ReactNode } from 'react'

export function Drawer({ title, onClose, children, testId = 'forensics-drawer', kind }: { title: ReactNode; onClose: () => void; children: ReactNode; testId?: string; kind?: string }) {
  const head = useRef<HTMLHeadingElement>(null)
  const id = useId()
  const close = useRef(onClose)
  useEffect(() => {
    close.current = onClose
  })
  useEffect(() => {
    const opener = document.activeElement instanceof HTMLElement || document.activeElement instanceof SVGElement ? (document.activeElement as HTMLElement | SVGElement) : null
    head.current?.focus({ preventScroll: true })
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault()
        close.current()
      }
    }
    document.addEventListener('keydown', onKey)
    return () => {
      document.removeEventListener('keydown', onKey)
      if (opener && opener.isConnected) opener.focus({ preventScroll: true })
    }
  }, [])
  return (
    <aside
      role="dialog"
      aria-modal="false"
      aria-labelledby={id}
      data-testid={testId}
      data-kind={kind}
      className="fixed inset-x-0 bottom-0 z-40 flex max-h-[72dvh] flex-col rounded-t-[8px] border border-line bg-card shadow-[0_-8px_24px_rgba(0,0,0,0.12)] md:inset-x-auto md:top-0 md:right-0 md:bottom-0 md:max-h-none md:w-[25rem] md:rounded-none md:border-y-0 md:border-r-0 md:shadow-[-8px_0_24px_rgba(0,0,0,0.10)]"
    >
      <div className="flex items-start justify-between gap-3 border-b border-line px-4 py-3">
        <h2 id={id} ref={head} tabIndex={-1} className="min-w-0 text-base font-medium outline-none">
          {title}
        </h2>
        <button type="button" onClick={onClose} className="shrink-0 rounded-[3px] border border-line px-2 py-0.5 text-xs text-muted hover:bg-surface" aria-label="Close">
          Close
        </button>
      </div>
      <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto px-4 py-3 text-sm leading-relaxed">{children}</div>
    </aside>
  )
}
