// "Connect wallet", with the clickwrap first: until this browser has agreed
// to the terms at TERMS_URL, the button opens "Before you connect" (one
// sentence, the Terms link in it, a small Privacy Policy link, nothing
// pre-checked). "Agree and connect" remembers the agreement and goes on to
// the wallet: straight to it when one is installed, else a picker. Once
// agreed, the button goes straight there. Every way to connect a wallet on
// the Holders view goes through here.
import { useState } from 'react'
import { SUGGESTED } from '../ownerWallet'
import type { HolderWallet } from './hooks'
import { Modal } from './Modal'
import { PRIVACY_URL, TERMS_URL, hasAgreed, rememberAgreement } from './terms'
import { plain, primary } from './ui'

type Step = 'terms' | 'pick' | null

export function ConnectWallet({ w, onConnect, label = 'Connect wallet', strong = false }: { w: HolderWallet; onConnect?: () => void; label?: string; strong?: boolean }) {
  const [step, setStep] = useState<Step>(null)
  const installed = w.wallets.filter((x) => x.installed)
  const connect = (name: string) => {
    setStep(null)
    onConnect?.()
    w.connectTo(name)
  }
  /** After the agreement: the one wallet at once, else the picker (or how to get one). */
  const proceed = () => {
    if (installed.length === 1) connect(installed[0].name)
    else setStep('pick')
  }
  const start = () => (hasAgreed(globalThis.localStorage) ? proceed() : setStep('terms'))
  return (
    <div className="flex">
      <button type="button" className={strong ? primary : plain} disabled={w.connecting} onClick={start} data-k="connect">
        {w.connecting ? `Connecting ${w.name ?? 'the wallet'}…` : label}
      </button>
      <Modal open={step === 'terms'} title="Before you connect" onClose={() => setStep(null)}>
        <p className="text-sm leading-relaxed" data-k="clickwrap">
          By connecting your wallet, you agree to Metavert's{' '}
          <a href={TERMS_URL} target="_blank" rel="noreferrer">
            Terms of Service
          </a>
          .
        </p>
        <p className="text-xs">
          <a href={PRIVACY_URL} target="_blank" rel="noreferrer" className="text-muted">
            Privacy Policy
          </a>
        </p>
        <div className="flex flex-wrap justify-end gap-2">
          <button type="button" className={plain} onClick={() => setStep(null)}>
            Cancel
          </button>
          <button
            type="button"
            className={primary}
            onClick={() => {
              rememberAgreement(globalThis.localStorage, new Date())
              proceed()
            }}
          >
            Agree and connect
          </button>
        </div>
      </Modal>
      <Modal open={step === 'pick'} title={installed.length ? 'Choose a wallet' : 'No Solana wallet found'} onClose={() => setStep(null)}>
        {installed.length ? (
          <div className="flex flex-col gap-2" role="group" aria-label="Connect a wallet">
            {installed.map((x) => (
              <button key={x.name} type="button" className={`${plain} justify-start`} onClick={() => connect(x.name)}>
                {x.icon && <img src={x.icon} alt="" className="h-4 w-4" />}
                Connect {x.name}
              </button>
            ))}
          </div>
        ) : (
          <p className="text-sm" data-k="no-wallet">
            Install{' '}
            {SUGGESTED.map((s, i) => (
              <span key={s.name}>
                {i > 0 && (i === SUGGESTED.length - 1 ? ' or ' : ', ')}
                <a href={s.url} target="_blank" rel="noreferrer">
                  {s.name}
                </a>
              </span>
            ))}
            , then come back to this page.
          </p>
        )}
        <div className="flex justify-end">
          <button type="button" className={plain} onClick={() => setStep(null)}>
            Cancel
          </button>
        </div>
      </Modal>
    </div>
  )
}
