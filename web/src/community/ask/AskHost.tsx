// Ask the Brain's host, mounted once by the app while the community edition is
// on: it reads GET /api/community/ask (so the buttons know whether to show),
// opens the panel when asked (a button, a coin's "Ask about this coin", or
// the address #/ask, which opens it whatever the mode), and loads the panel's
// code the first time. Never in the stream or broadcast views. Signed in or
// out anywhere else (the header's chip, Holders, another tab), it reads again
// at once; signed out or in as another wallet, what Ask knew of the last
// wallet goes first.
import { Suspense, lazy, useEffect, useRef, useState } from 'react'
import { useOnSessionChange } from '../sessionHooks'
import { askInfoNow, buttonShown, onOpenAsk, refreshAskInfo, setAskInfo } from './ask'

const AskPanel = lazy(() => import('./AskPanel'))

/** #/ask, or #/ask/<a coin's address>. */
const ASK_HASH = /^#\/ask(?:\/([1-9A-HJ-NP-Za-km-z]{32,44}))?\/?$/

export function AskHost({ hidden = false }: { hidden?: boolean }) {
  const [open, setOpen] = useState(false)
  const [ever, setEver] = useState(false)
  const [request, setRequest] = useState<{ about: string | null; question?: string | null; n: number }>({ about: null, n: 0 })
  const opener = useRef<HTMLElement | null>(null)

  // Signed out, or in as another wallet: nothing of the last wallet stays while it reads again.
  useOnSessionChange((s) => {
    const info = askInfoNow()
    if (info?.signed_in && info.wallet !== s.wallet) setAskInfo({ ...info, signed_in: false, wallet: null, you: null })
    void refreshAskInfo()
  })

  useEffect(() => {
    if (hidden) return
    let prefetch: ReturnType<typeof setTimeout> | undefined
    // Once Ask is open to this visitor, the panel's code loads in the background, so the first open is quick.
    void refreshAskInfo().then((v) => {
      if (buttonShown(v)) prefetch = setTimeout(() => void import('./AskPanel'), 1500)
    })
    let last = Date.now()
    const onFocus = () => {
      if (Date.now() - last < 30_000) return
      last = Date.now()
      void refreshAskInfo()
    }
    addEventListener('focus', onFocus)
    return () => {
      clearTimeout(prefetch)
      removeEventListener('focus', onFocus)
    }
  }, [hidden])

  useEffect(() => {
    if (hidden) return
    const show = (about: string | null, question: string | null = null) => {
      if (document.activeElement instanceof HTMLElement && document.activeElement !== document.body) opener.current = document.activeElement
      setRequest((r) => ({ about, question, n: r.n + 1 }))
      setEver(true)
      setOpen(true)
    }
    const off = onOpenAsk((r) => show(r.about ?? null, r.question ?? null))
    // Any other page (a link in an answer, a card's link) closes the panel: it would otherwise cover the page.
    const onHash = () => {
      const m = ASK_HASH.exec(location.hash)
      if (m) show(m[1] ?? null)
      else setOpen(false)
    }
    onHash()
    addEventListener('hashchange', onHash)
    return () => {
      off()
      removeEventListener('hashchange', onHash)
    }
  }, [hidden])

  if (hidden || !ever) return null
  const close = () => {
    setOpen(false)
    if (ASK_HASH.test(location.hash)) history.replaceState(null, '', '#/braincam')
    const o = opener.current
    opener.current = null
    if (o?.isConnected) setTimeout(() => o.focus(), 0)
  }
  return (
    <Suspense fallback={null}>
      <AskPanel open={open} request={request} onClose={close} />
    </Suspense>
  )
}
