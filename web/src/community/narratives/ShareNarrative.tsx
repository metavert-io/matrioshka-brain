// "Share" on a narrative's page: today's card for the narrative
// ("#ai this week: 312 people, growing, culture moved 6 h first"), one a
// narrative a UTC day for everyone, made the first time anyone asks (the
// brain checks its words first, as it checks a shared answer's). Then, in a
// styled dialog: the card's picture, its link to copy, to post on X or send
// on Telegram yourself (the site never posts for you), and its page. No
// wallet or sign-in needed: the card says only public facts.
import { useState } from 'react'
import { Modal } from '../Modal'
import { plain, primary } from '../ui'
import { postLinks } from '../share/share'
import { CardError, vizApi, type CardMade } from './viz'

type Step = { s: 'idle' } | { s: 'busy' } | { s: 'done'; card: CardMade } | { s: 'error'; text: string }

export function ShareNarrative({ slug, label }: { slug: string; label: string }) {
  const [step, setStep] = useState<Step>({ s: 'idle' })
  const [copied, setCopied] = useState<'yes' | 'select' | null>(null)
  const go = async () => {
    setStep({ s: 'busy' })
    try {
      setStep({ s: 'done', card: await vizApi.card(slug) })
    } catch (e) {
      setStep({ s: 'error', text: e instanceof CardError ? e.message : 'The brain didn’t answer; it may be restarting. Try again in a minute.' })
    }
  }
  const card = step.s === 'done' ? step.card : null
  const copy = async () => {
    if (!card) return
    try {
      await navigator.clipboard.writeText(card.link)
      setCopied('yes')
    } catch {
      const el = document.querySelector('[data-k=narrative-share-link]')
      if (el) getSelection()?.selectAllChildren(el)
      setCopied('select')
    }
    setTimeout(() => setCopied(null), 2500)
  }
  const posts = card ? postLinks(card.link, card.title) : null
  return (
    <>
      <button type="button" data-testid="narrative-share" disabled={step.s === 'busy'} onClick={() => void go()} className="inline-flex items-center gap-1.5 rounded-lg border border-line px-3 py-1.5 text-sm hover:bg-card disabled:opacity-60">
        <svg viewBox="0 0 16 16" className="h-3.5 w-3.5" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <path d="M8 2v8M4.5 5.5 8 2l3.5 3.5M3 9.5V13h10V9.5" />
        </svg>
        {step.s === 'busy' ? 'Making the card…' : 'Share'}
      </button>
      {step.s === 'error' && (
        <span role="alert" data-k="narrative-share-error" className="basis-full text-xs sm:basis-auto" style={{ color: 'var(--st-critical)' }}>
          {step.text}
        </span>
      )}
      <Modal open={!!card} title={`Share ${label}`} onClose={() => setStep({ s: 'idle' })} wide>
        {card && posts && (
          <div data-testid="narrative-shared" className="flex flex-col gap-3 text-sm">
            <img src={card.image} alt={`The card: ${card.title}`} width={1200} height={630} className="aspect-[1200/630] h-auto w-full rounded-[4px] border border-line bg-surface object-contain" />
            <p className="text-muted">{card.existing ? 'Today’s card for this narrative (one a day, the same for everyone).' : 'Made. Anyone with the link sees this week’s facts about the narrative. One card a day, the same for everyone.'}</p>
            <div className="flex flex-wrap items-center gap-2">
              <code data-k="narrative-share-link" className="min-w-0 flex-1 rounded-[3px] bg-surface px-2 py-1 font-mono text-xs break-all select-all">
                {card.link}
              </code>
              <button type="button" className={`${plain} px-2.5 py-1 text-xs`} onClick={() => void copy()} data-k="narrative-share-copy">
                {copied === 'yes' ? 'Copied' : copied === 'select' ? 'Selected: copy it' : 'Copy'}
              </button>
            </div>
            <p className="flex flex-wrap gap-x-4 gap-y-1 text-xs">
              <a href={posts.x} target="_blank" rel="noopener noreferrer" data-k="narrative-share-x">
                Post on X
              </a>
              <a href={posts.telegram} target="_blank" rel="noopener noreferrer" data-k="narrative-share-telegram">
                Send on Telegram
              </a>
              <a href={card.url} target="_blank" rel="noopener" data-k="narrative-share-open">
                Open the page
              </a>
            </p>
            <p className="text-xs text-muted">Facts from Solana, not advice.</p>
            <div className="flex justify-end">
              <button type="button" className={primary} onClick={() => setStep({ s: 'idle' })}>
                Done
              </button>
            </div>
          </div>
        )}
      </Modal>
    </>
  )
}
