// Ask the Brain's buttons: the spark "Ask" in the site header and on the Brain
// Cam page, and "Ask about this coin" on a coin's card and its check. Each
// shows only while Ask is open to this visitor (on for everyone, or in a
// closed test for a tester's wallet); the stream and broadcast views never
// render them. Light on purpose: the panel itself loads only when opened.
import { buttonShown, openAsk } from './ask'
import { useAskInfo } from './useAskInfo'

export function Spark({ className = 'h-4 w-4' }: { className?: string }) {
  return (
    <svg viewBox="0 0 16 16" className={`shrink-0 ${className}`} fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M8 1.5l1.4 4.1 4.1 1.4-4.1 1.4L8 12.5 6.6 8.4 2.5 7l4.1-1.4z" />
      <path d="M13 11.5l.5 1.5 1.5.5-1.5.5-.5 1.5-.5-1.5-1.5-.5 1.5-.5z" />
    </svg>
  )
}

/** The "Ask" button: `header` (the site's bar, a pill like the wallet chip) or `page` (the Brain Cam's buttons). */
export function AskButton({ variant = 'header' }: { variant?: 'header' | 'page' }) {
  const info = useAskInfo()
  if (!buttonShown(info)) return null
  const cls =
    variant === 'header'
      ? 'inline-flex items-center gap-1.5 rounded-full border border-line px-3 py-1 text-ink hover:bg-surface'
      : 'inline-flex items-center gap-2 rounded-lg border border-line px-3 py-1.5 text-sm hover:bg-card'
  return (
    <button type="button" className={cls} onClick={() => openAsk()} data-testid={variant === 'header' ? 'ask-button' : 'ask-button-page'} aria-haspopup="dialog" title="Ask the Brain (beta)">
      <Spark />
      {variant === 'header' ? 'Ask' : 'Ask the Brain'}
    </button>
  )
}

/** "Ask about this coin": opens the panel with the coin (a pool or a mint) as the subject. */
export function AskAbout({ about, onOpen, className }: { about: string; onOpen?: () => void; className?: string }) {
  const info = useAskInfo()
  if (!buttonShown(info)) return null
  return (
    <button
      type="button"
      data-testid="ask-about"
      className={className ?? 'inline-flex items-center gap-1.5 text-accent underline decoration-accent/40 underline-offset-2 hover:decoration-accent'}
      onClick={() => {
        onOpen?.()
        openAsk({ about })
      }}
    >
      <Spark className="h-3.5 w-3.5" />
      Ask about this coin
    </button>
  )
}
