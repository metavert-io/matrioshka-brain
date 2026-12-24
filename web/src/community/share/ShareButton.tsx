// Sharing in the Ask panel: "Share" under each of the holder's finished
// answers (an answer that read the wallet's own coins asks first, in a styled
// dialog: it shows coins they hold), then its link to copy, to post on X or
// send on Telegram themselves (the site never posts for them), and the
// holder's own shares under their history, each deleted with a styled
// confirm. The page shows the question and answer, never the wallet.
import { useCallback, useEffect, useState } from 'react'
import { Modal } from '../Modal'
import { plain, primary } from '../ui'
import type { Turn } from '../ask/ask'
import { GoHint, GoProgress, GoShared, GoSharesNote } from '../go/GoReach'
import { BAGS_WARNING, ShareError, capWords, postLinks, readsWallet, shareApi, shareLink, shareable, sharedQuestion, type Made, type Mine, type ShareSummary } from './share'

type Step = { s: 'idle' } | { s: 'confirm' } | { s: 'busy' } | { s: 'done'; made: Made } | { s: 'error'; text: string }

const words = (e: unknown) => (e instanceof ShareError ? e.message : 'The brain didn’t answer; it may be restarting. Try again in a minute.')

/** "Share" for one of the holder's own finished answers. `carried`: an earlier turn of its conversation read the
 * wallet (`readsWalletSoFar`), so this one asks first too. */
export function ShareTurn({ t, carried = false }: { t: Turn; carried?: boolean }) {
  const [step, setStep] = useState<Step>({ s: 'idle' })
  if (!shareable(t)) return null
  const bags = carried || readsWallet(t)
  const go = async () => {
    setStep({ s: 'busy' })
    try {
      setStep({ s: 'done', made: await shareApi.create(t.id) })
    } catch (e) {
      setStep({ s: 'error', text: words(e) })
    }
  }
  return (
    <div data-testid="ask-share" className="flex flex-col gap-2">
      {step.s === 'done' ? (
        <Shared made={step.made} />
      ) : (
        <div className="flex flex-wrap items-center gap-2">
          <button type="button" className={`${plain} px-2.5 py-1 text-xs`} disabled={step.s === 'busy'} onClick={() => (bags ? setStep({ s: 'confirm' }) : void go())} data-k="ask-share-button">
            {step.s === 'busy' ? 'Sharing…' : 'Share'}
          </button>
          {step.s === 'error' && (
            <span role="alert" data-k="ask-share-error" className="text-xs" style={{ color: 'var(--st-critical)' }}>
              {step.text}
            </span>
          )}
        </div>
      )}
      {step.s !== 'done' && <GoHint />}
      <Modal open={step.s === 'confirm'} title="Share this answer?" onClose={() => setStep({ s: 'idle' })}>
        <p className="text-sm" data-k="ask-share-warning">
          {BAGS_WARNING}
        </p>
        <p className="text-sm text-muted">The page shows the coins, never your wallet or how much you hold.</p>
        <div className="flex flex-wrap justify-end gap-2">
          <button type="button" className={plain} onClick={() => setStep({ s: 'idle' })}>
            Cancel
          </button>
          <button type="button" className={primary} onClick={() => void go()} data-k="ask-share-confirm">
            Share it
          </button>
        </div>
      </Modal>
    </div>
  )
}

function Shared({ made }: { made: Made }) {
  const link = shareLink(made.share, location.origin)
  const [copied, setCopied] = useState<'yes' | 'select' | null>(null)
  // The question as the brain shared it (the wallet taken out, amounts masked), never as typed.
  const posts = postLinks(link, sharedQuestion(made))
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(link)
      setCopied('yes')
    } catch {
      const el = document.querySelector(`[data-share-link="${made.share.id}"]`)
      if (el) getSelection()?.selectAllChildren(el)
      setCopied('select')
    }
    setTimeout(() => setCopied(null), 2500)
  }
  return (
    <div data-testid="ask-shared" className="flex flex-col gap-2 rounded-[3px] border border-line px-3 py-2.5 text-sm">
      <p className="text-muted">{made.existing ? 'You shared this answer before; here’s its link.' : 'Shared. Anyone with the link sees the question and the answer, not your wallet.'}</p>
      <div className="flex flex-wrap items-center gap-2">
        <code data-share-link={made.share.id} className="min-w-0 flex-1 rounded-[3px] bg-surface px-2 py-1 font-mono text-xs break-all select-all">
          {link}
        </code>
        <button type="button" className={`${plain} px-2.5 py-1 text-xs`} onClick={() => void copy()} data-k="ask-share-copy">
          {copied === 'yes' ? 'Copied' : copied === 'select' ? 'Selected: copy it' : 'Copy'}
        </button>
      </div>
      <p className="flex flex-wrap gap-x-4 gap-y-1 text-xs">
        <a href={posts.x} target="_blank" rel="noopener noreferrer" data-k="ask-share-x">
          Post on X
        </a>
        <a href={posts.telegram} target="_blank" rel="noopener noreferrer" data-k="ask-share-telegram">
          Send on Telegram
        </a>
        <a href={made.share.url} target="_blank" rel="noopener" data-k="ask-share-open">
          Open the page
        </a>
      </p>
      <p className="text-xs text-muted">{capWords(made.made_today, made.cap)} Delete it any time under History.</p>
      <GoShared />
    </div>
  )
}

/** The holder's shared answers, newest first, each to open or delete. */
export function MyShares({ now }: { now: number }) {
  const [mine, setMine] = useState<Mine | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [confirm, setConfirm] = useState<ShareSummary | null>(null)
  const [busy, setBusy] = useState(false)
  const read = useCallback(async () => {
    try {
      setMine(await shareApi.mine())
      setError(null)
    } catch (e) {
      // A brain without sharing: nothing to show.
      if (e instanceof ShareError && e.status === 404) return setMine({ shares: [], made_today: 0, cap: 20 })
      setError(words(e))
    }
  }, [])
  useEffect(() => {
    const t = setTimeout(() => void read(), 0)
    return () => clearTimeout(t)
  }, [read])
  const remove = async () => {
    if (!confirm) return
    setBusy(true)
    try {
      await shareApi.remove(confirm.id)
      setConfirm(null)
      await read()
    } catch (e) {
      setError(words(e))
      setConfirm(null)
    } finally {
      setBusy(false)
    }
  }
  return (
    <section data-testid="ask-my-shares" aria-label="Your shared answers" className="flex flex-col gap-2 border-t border-line pt-3">
      <h3 className="text-sm font-medium">Your shared answers</h3>
      <GoSharesNote refresh={mine?.shares.length ?? 0} />
      {error && (
        <p role="alert" className="text-sm" style={{ color: 'var(--st-critical)' }}>
          {error}
        </p>
      )}
      {!mine && !error && <p className="text-sm text-muted">Reading your shares…</p>}
      {mine && mine.shares.length === 0 && <p className="text-sm text-muted">Nothing shared yet. “Share” under an answer makes a page anyone can open, without your wallet.</p>}
      {mine && mine.shares.length > 0 && (
        <ul className="flex flex-col gap-1.5">
          {mine.shares.map((s) => (
            <li key={s.id} data-share={s.id} className="flex items-center gap-2 rounded-[3px] border border-line px-3 py-2">
              <a href={s.url} target="_blank" rel="noopener" className="min-w-0 flex-1 no-underline" style={{ color: 'inherit' }}>
                <span className="block truncate text-sm">{s.question || 'A shared answer'}</span>
                <span className="text-xs text-muted">{shareAgo(s.created_at, now)}</span>
                <GoProgress id={s.id} />
              </a>
              <button type="button" className={`${plain} px-2 py-0.5 text-xs`} onClick={() => setConfirm(s)} aria-label={`Delete the share “${s.question || 'A shared answer'}”`} data-k="ask-share-delete">
                Delete
              </button>
            </li>
          ))}
        </ul>
      )}
      {mine && <p className="text-xs text-muted">{capWords(mine.made_today, mine.cap)}</p>}
      <Modal open={!!confirm} title="Delete this shared answer?" onClose={() => setConfirm(null)}>
        <p className="text-sm">Its page and picture stop working for everyone at once. Places that already show its preview may keep that copy for a while.</p>
        <div className="flex flex-wrap justify-end gap-2">
          <button type="button" className={plain} onClick={() => setConfirm(null)}>
            Cancel
          </button>
          <button type="button" className={primary} disabled={busy} onClick={() => void remove()} data-k="ask-share-delete-confirm">
            {busy ? 'Deleting…' : 'Delete'}
          </button>
        </div>
      </Modal>
    </section>
  )
}

function shareAgo(t: number, now: number): string {
  const m = Math.max(0, Math.round((now - t) / 60_000))
  if (m < 1) return 'shared just now'
  if (m < 60) return `shared ${m} min ago`
  const h = Math.round(m / 60)
  if (h < 24) return `shared ${h} h ago`
  const d = Math.round(h / 24)
  return d === 1 ? 'shared yesterday' : `shared ${d} days ago`
}
