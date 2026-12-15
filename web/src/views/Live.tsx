import { useCallback, useMemo, useState, type ReactNode } from 'react'
import { api, liveApi, v1 } from '../api'
import { Attribution, Badge, BasisTag, Meter, Notice, PageHeader, StatTile, type Health, type Source } from '../components/ui'
import { cantLoad } from '../states'
import { clock, int, short, when } from '../format'
import { usePoll } from '../hooks'
import {
  agreementRows,
  bps,
  brainRole,
  entryWords,
  explorer,
  feeAmount,
  fitRows,
  formFrom,
  fromBase64,
  limitRows,
  ledgerSummary,
  limitsFromForm,
  newestView,
  ms,
  rate,
  reasonBars,
  sentWords,
  signedSol,
  solAmount,
  toLamports,
  type Action,
  type CalibrationLedger,
  type LimitsForm,
  type LiveExecStats,
  type MandateView,
  type Network,
  type SentResponse,
  type ShadowReport,
  type Stamped,
  type TxRequest,
  type TxResponse,
} from '../live'
import { SUGGESTED, useOwnerWallet, type OwnerWallet } from '../ownerWallet'
import { WalletShell } from '../wallet'

const TOKEN_KEY = 'mb.owner_token'
const button = 'rounded-[3px] border px-3 py-1.5 text-sm transition-[transform,background-color] active:translate-y-px disabled:opacity-50'
const plain = `${button} border-line hover:bg-surface`
const primary = `${button} border-transparent bg-ink text-bg`
const input = 'w-full min-w-0 rounded-[3px] border border-line bg-bg px-2.5 py-1.5 text-sm'

function Card({ title, note, children, sources, aside, className = '' }: { title: string; note?: ReactNode; children: ReactNode; sources?: Source[]; aside?: ReactNode; className?: string }) {
  return (
    <section aria-label={title} className={`flex min-w-0 flex-col gap-4 rounded-[4px] border border-line bg-card p-5 ${className}`}>
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0">
          <h2 className="text-base font-medium">{title}</h2>
          {note && <p className="text-sm text-muted">{note}</p>}
        </div>
        {aside}
      </div>
      {children}
      {sources && <Attribution sources={sources} />}
    </section>
  )
}

/** The mandate, shadow mode, the calibration gates and the ledger. */
export function Live() {
  return (
    <>
      <PageHeader
        title="Live"
        note="What the brain may do with real money, how its paper decisions fare as real transactions simulated on mainnet, and the calibration trades. Each figure says whether it is live (real money on chain) or a simulation."
      >
        <BasisTag basis="live" />
        <BasisTag basis="simulation" />
      </PageHeader>
      <MandatePanel />
      <ShadowPanel />
      <GatesPanel />
      <CalibrationPanel />
    </>
  )
}

// ---- the mandate ----

function NetworkChip({ n }: { n: Network }) {
  const main = n.name === 'mainnet'
  return (
    <span
      data-network={n.name}
      className="inline-flex items-center gap-2 rounded-[3px] border-2 px-2.5 py-1 text-sm font-semibold tracking-widest"
      style={{ borderColor: main ? 'var(--st-critical)' : 'var(--p-ink)' }}
    >
      {n.label}
      <span className="text-xs font-normal tracking-normal text-muted">{main ? 'real money' : 'test money'}</span>
    </span>
  )
}

/** The mandate view, stamped with when it was asked for. */
const askMandate = (): Promise<Stamped<MandateView>> => {
  const at = performance.now()
  return liveApi.mandate().then((view) => ({ view, at }))
}

function MandatePanel() {
  const m = usePoll(askMandate, 10_000)
  // The view the owner's last action returned, until a newer poll.
  const [fresh, setFresh] = useState<Stamped<MandateView> | null>(null)
  const v = newestView(m.data, fresh)
  const onFresh = useCallback((view: MandateView) => setFresh({ view, at: performance.now() }), [])
  if (!v) {
    return (
      <Card title="Mandate" note="What the brain's key may do, on chain and in the signer.">
        {m.error ? <Notice state="error">{cantLoad('the mandate', m.error)}</Notice> : <Notice state="loading">Loading…</Notice>}
      </Card>
    )
  }
  if (!v.configured) {
    return (
      <Card title="Mandate" note="What the brain's key may do, on chain and in the signer.">
        <Badge health="warning" label={`Off: ${v.reason}`} />
      </Card>
    )
  }
  return (
    <WalletShell endpoint={v.network.public_rpc}>
      <MandateBody v={v} onFresh={onFresh} />
    </WalletShell>
  )
}

function MandateBody({ v, onFresh }: { v: Extract<MandateView, { configured: true }>; onFresh: (v: MandateView) => void }) {
  const wallet = useOwnerWallet()
  const [token, setToken] = useState(() => sessionStorage.getItem(TOKEN_KEY) ?? '')
  const role = brainRole(v)
  const swig = v.swig
  return (
    <Card
      title="Mandate"
      note={v.note}
      aside={<NetworkChip n={v.network} />}
      sources={['brain']}
    >
      <div className="grid gap-4 lg:grid-cols-2">
        <div className="flex min-w-0 flex-col gap-3">
          <h3 className="text-sm font-medium">Your wallet</h3>
          <WalletPicker w={wallet} />
          <label className="flex flex-col gap-1 text-sm">
            <span className="text-muted">Owner token (for the brain)</span>
            <input type="password" autoComplete="off" value={token} onChange={(e) => setToken(e.target.value)} className={`${input} font-mono`} placeholder="MB_OWNER_TOKEN" />
          </label>
        </div>
        <div className="flex min-w-0 flex-col gap-2 text-sm">
          <h3 className="text-sm font-medium">The brain's key</h3>
          {v.signer.running && v.signer.session_key ? (
            <>
              <Badge health="good" label="Signer running" />
              <KeyLine label="Session key" value={v.signer.session_key} network={v.network.name} />
            </>
          ) : (
            <Badge health="critical" label={v.signer.error ?? 'No signer'} />
          )}
          {swig ? (
            <>
              <KeyLine label="Swig wallet" value={swig.wallet} network={v.network.name} />
              {swig.error ? (
                <Badge health="warning" label={swig.error} />
              ) : (
                <p data-k="balance">
                  <span className="text-muted">Balance </span>
                  <span className="num font-mono">{solAmount(swig.balance_lamports ?? 0)}</span> <BasisTag basis="live" />
                </p>
              )}
              {swig.exists === false && <Badge health="warning" label="Not on chain yet" />}
              <Badge
                health={role ? (v.in_sync ? 'good' : 'warning') : 'serious'}
                label={role ? (v.in_sync ? `Role ${role.id}: the signer has the same limits` : `Role ${role.id}: the signer's limits differ; confirm the last change`) : 'Revoked: the brain can move nothing'}
              />
            </>
          ) : (
            <p className="text-muted">No Swig wallet yet. Create one below: your wallet owns it, the brain trades from it within the limits.</p>
          )}
        </div>
      </div>

      {role && <LimitsTable v={v} />}
      <ExecutorLine />
      <Actions v={v} wallet={wallet} token={token} onFresh={onFresh} />
      {v.history.length > 0 && (
        <details className="text-sm">
          <summary className="cursor-pointer text-muted">Recent changes ({v.history.length})</summary>
          <ul className="mt-2 flex flex-col gap-1" data-k="history">
            {v.history.map((h) => (
              <li key={h.signature} className="flex flex-wrap gap-x-2">
                <span className="num font-mono text-xs text-muted">{when(new Date(h.at))}</span>
                <span>{h.summary ?? h.action}</span>
                <span className="text-muted">{h.status}</span>
                <a href={explorer('tx', h.signature, v.network.name)} target="_blank" rel="noreferrer" className="font-mono text-xs">
                  {short(h.signature)}
                </a>
              </li>
            ))}
          </ul>
        </details>
      )}
    </Card>
  )
}

function KeyLine({ label, value, network }: { label: string; value: string; network: Network['name'] }) {
  return (
    <p className="flex flex-wrap items-baseline gap-x-2">
      <span className="text-muted">{label}</span>
      <a href={explorer('address', value, network)} target="_blank" rel="noreferrer" className="num break-all font-mono text-xs" title={value}>
        {value}
      </a>
    </p>
  )
}

function WalletPicker({ w }: { w: OwnerWallet }) {
  if (w.address) {
    return (
      <div className="flex flex-wrap items-center gap-2 text-sm" data-k="connected">
        <Badge health="good" label={`${w.name}: ${short(w.address)}`} />
        <button type="button" className={plain} onClick={w.disconnect}>
          Disconnect
        </button>
      </div>
    )
  }
  const installed = w.wallets.filter((x) => x.installed)
  return (
    <div className="flex flex-col gap-2 text-sm">
      {installed.length > 0 ? (
        <div className="flex flex-wrap gap-2" role="group" aria-label="Connect a wallet">
          {installed.map((x) => (
            <button key={x.name} type="button" disabled={w.connecting} className={`${plain} inline-flex items-center gap-2`} onClick={() => w.connectTo(x.name)}>
              {x.icon && <img src={x.icon} alt="" className="h-4 w-4" />}
              Connect {x.name}
            </button>
          ))}
        </div>
      ) : (
        <p className="text-muted">
          No wallet found in this browser. Install{' '}
          {SUGGESTED.map((s, i) => (
            <span key={s.name}>
              {i > 0 && (i === SUGGESTED.length - 1 ? ' or ' : ', ')}
              <a href={s.url} target="_blank" rel="noreferrer">
                {s.name}
              </a>
            </span>
          ))}
          .
        </p>
      )}
      {w.error && <Badge health="critical" label={w.error} />}
    </div>
  )
}

function LimitsTable({ v }: { v: Extract<MandateView, { configured: true }> }) {
  const rows = limitRows(brainRole(v))
  return (
    <div className="flex min-w-0 flex-col gap-2">
      <h3 className="flex items-center gap-2 text-sm font-medium">
        Limits on chain <BasisTag basis="live" />
      </h3>
      <div className="scroll-x overflow-x-auto">
        <table className="w-full min-w-[30rem] text-sm" data-k="limits">
          <thead className="text-left text-xs text-muted">
            <tr>
              <th className="py-1 pr-3 font-medium">Limit</th>
              <th className="py-1 pr-3 text-right font-medium">Per window</th>
              <th className="py-1 pr-3 text-right font-medium">Left now</th>
              <th className="w-1/4 py-1 font-medium">Used</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((r) => (
              <tr key={r.key} data-limit={r.key} className="border-t border-line">
                <td className="whitespace-nowrap py-1.5 pr-3">{r.label}</td>
                <td className="num py-1.5 pr-3 text-right font-mono text-xs" data-k="per">
                  {r.perWindow} <span className="font-sans text-muted">/ {r.window}</span>
                </td>
                <td className="num py-1.5 pr-3 text-right font-mono text-xs" data-k="left">
                  {r.left}
                </td>
                <td className="py-1.5">
                  <Meter value={r.used} max={Math.max(1, r.limit)} label={`${r.label}: used of the window`} />
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <p className="text-xs text-muted">Swig refills a limit at its first use after the window ends. The brain can sell a token only if it is listed here.</p>
    </div>
  )
}

const LIVE_STATES: Record<string, { health: Health; label: string }> = {
  off: { health: 'warning', label: 'Live executor off (MB_LIVE not set)' },
  ok: { health: 'good', label: 'Live executor running' },
  mismatch: { health: 'critical', label: 'Wallet and positions disagree: those tokens are blocked' },
  degraded: { health: 'serious', label: 'Live executor degraded' },
}

/** The engine's live executor, from the status (if the engine reports it). */
function ExecutorLine() {
  const s = usePoll(api.status, 5000)
  const live: LiveExecStats | undefined = s.data?.engine?.stats?.live
  if (!live) return null
  const st = LIVE_STATES[live.state] ?? { health: 'warning' as Health, label: live.state }
  return (
    <div className="flex flex-col gap-1 text-sm" data-k="executor">
      <div className="flex flex-wrap items-center gap-2">
        <Badge health={st.health} label={st.label} />
        <BasisTag basis="live" />
      </div>
      {live.detail && <p className="text-xs text-muted">{live.detail}</p>}
      <p className="num font-mono text-xs text-muted">
        {int(live.sent)} sent · {int(live.landed)} landed · {int(live.failed)} failed · {int(live.not_landed)} not landed · {int(live.unknown)} unknown · {int(live.in_flight)} in flight
      </p>
      {live.mismatches.map((x) => (
        <p key={x.asset} className="text-xs">
          <span className="font-mono">{short(x.asset)}</span>: expected {int(x.expected)}, wallet has {int(x.found)}
        </p>
      ))}
    </div>
  )
}

type Step = { kind: 'idle' } | { kind: 'confirm'; built: TxResponse } | { kind: 'signing'; built: TxResponse } | { kind: 'done'; r: SentResponse }

function Actions({ v, wallet, token, onFresh }: { v: Extract<MandateView, { configured: true }>; wallet: OwnerWallet; token: string; onFresh: (v: MandateView) => void }) {
  const role = brainRole(v)
  const has = !!v.swig?.exists
  const [tab, setTab] = useState<Action>(has ? 'update' : 'create')
  const [form, setForm] = useState<LimitsForm>(() => formFrom(v))
  const [amount, setAmount] = useState('0.1')
  const [step, setStep] = useState<Step>({ kind: 'idle' })
  const [busy, setBusy] = useState(false)
  const [err, setErr] = useState<string | null>(null)
  const ready = !!wallet.address && !!token
  const tabs: { a: Action; label: string; show: boolean }[] = [
    { a: 'create', label: 'Create', show: !has },
    { a: 'update', label: 'Change limits', show: has },
    { a: 'fund', label: 'Fund', show: has },
    { a: 'withdraw', label: 'Withdraw', show: has },
    { a: 'revoke', label: 'Revoke', show: has && !!role },
  ]
  const active = tabs.find((t) => t.a === tab && t.show) ? tab : (tabs.find((t) => t.show)?.a ?? 'create')

  const build = async () => {
    setErr(null)
    if (!wallet.address) return setErr('Connect your wallet first.')
    const req: TxRequest = { action: active, owner: wallet.address }
    if (active === 'create' || active === 'update') {
      const l = limitsFromForm(form, active === 'create' ? v.defaults.max_tokens_create : v.defaults.max_tokens_change)
      if (!l.ok) return setErr(l.error)
      req.limits = l.limits
    }
    if (active === 'fund' || active === 'withdraw') {
      const lamports = toLamports(amount)
      if (lamports == null) return setErr('Enter a positive SOL amount.')
      req.lamports = lamports
    }
    setBusy(true)
    try {
      sessionStorage.setItem(TOKEN_KEY, token)
      setStep({ kind: 'confirm', built: await liveApi.mandateTx(token, req) })
    } catch (e) {
      setErr((e as Error).message)
    } finally {
      setBusy(false)
    }
  }

  const sign = async (built: TxResponse) => {
    setErr(null)
    setStep({ kind: 'signing', built })
    let signature: string
    try {
      signature = await wallet.signAndSend(fromBase64(built.tx))
    } catch (e) {
      setStep({ kind: 'confirm', built })
      return setErr(`The wallet didn't send it: ${(e as Error).message || 'refused'}`)
    }
    try {
      let r = await liveApi.mandateSent(token, signature)
      for (let i = 0; i < 4 && r.status === 'unknown'; i++) {
        await new Promise((ok) => setTimeout(ok, 3000))
        r = await liveApi.mandateSent(token, signature)
      }
      setStep({ kind: 'done', r })
      onFresh(r.view)
      if (r.view.configured) setForm(formFrom(r.view))
    } catch (e) {
      setStep({ kind: 'idle' })
      setErr(`Sent (${short(signature)}), but the brain couldn't confirm it: ${(e as Error).message}`)
    }
  }

  return (
    <div className="flex min-w-0 flex-col gap-3 border-t border-line pt-4" data-k="actions">
      <div className="scroll-x flex gap-1 overflow-x-auto" role="tablist" aria-label="Mandate actions">
        {tabs
          .filter((t) => t.show)
          .map((t) => (
            <button
              key={t.a}
              type="button"
              role="tab"
              aria-selected={active === t.a}
              onClick={() => {
                setTab(t.a)
                setStep({ kind: 'idle' })
                setErr(null)
              }}
              className={`whitespace-nowrap rounded-[3px] px-3 py-1.5 text-sm ${active === t.a ? 'bg-ink text-bg' : 'text-muted hover:text-ink'}`}
            >
              {t.label}
            </button>
          ))}
      </div>

      {step.kind === 'idle' || step.kind === 'done' ? (
        <>
          {(active === 'create' || active === 'update') && <LimitsEditor form={form} setForm={setForm} max={active === 'create' ? v.defaults.max_tokens_create : v.defaults.max_tokens_change} />}
          {(active === 'fund' || active === 'withdraw') && (
            <label className="flex max-w-xs flex-col gap-1 text-sm">
              <span className="text-muted">{active === 'fund' ? 'SOL to send to the Swig wallet' : 'SOL to bring back to your wallet'}</span>
              <input inputMode="decimal" value={amount} onChange={(e) => setAmount(e.target.value)} className={`${input} num font-mono`} aria-label="Amount in SOL" />
              {active === 'withdraw' && <span className="text-xs text-muted">The wallet keeps {solAmount(v.defaults.wallet_reserve_lamports)} for rent.</span>}
            </label>
          )}
          {active === 'revoke' && <p className="text-sm">Removes the brain's role: its key can't move anything until you give it limits again. The money stays in the Swig wallet.</p>}
          <div className="flex flex-wrap items-center gap-2">
            <button type="button" className={primary} disabled={busy || !ready} onClick={build}>
              {busy ? 'Preparing…' : 'Review'}
            </button>
            {!ready && <span className="text-xs text-muted">{!wallet.address ? 'Connect your wallet' : 'Enter the owner token'} first.</span>}
          </div>
        </>
      ) : (
        <Confirm step={step} v={v} wallet={wallet} onSign={sign} onCancel={() => setStep({ kind: 'idle' })} />
      )}

      {err && (
        <p role="alert" className="text-sm">
          <Badge health="critical" label={err} />
        </p>
      )}
      {step.kind === 'done' && <Result r={step.r} network={v.network.name} />}
    </div>
  )
}

/** The styled confirmation: what the transaction does, then the wallet. */
function Confirm({ step, v, wallet, onSign, onCancel }: { step: Extract<Step, { kind: 'confirm' | 'signing' }>; v: Extract<MandateView, { configured: true }>; wallet: OwnerWallet; onSign: (b: TxResponse) => void; onCancel: () => void }) {
  const b = step.built
  const main = v.network.name === 'mainnet'
  return (
    <div role="dialog" aria-label={b.summary} className="flex flex-col gap-3 rounded-[4px] border-2 p-4" style={{ borderColor: main ? 'var(--st-critical)' : 'var(--p-line)' }} data-k="confirm">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3 className="font-medium">{b.summary}</h3>
        <NetworkChip n={v.network} />
      </div>
      <ul className="flex list-disc flex-col gap-1 pl-5 text-sm">
        {b.lines.map((l) => (
          <li key={l}>{l}</li>
        ))}
      </ul>
      <div className="flex flex-wrap gap-2">
        <button type="button" className={primary} disabled={step.kind === 'signing'} onClick={() => onSign(b)}>
          {step.kind === 'signing' ? `Waiting for ${wallet.name ?? 'the wallet'}…` : `Sign with ${wallet.name ?? 'your wallet'}`}
        </button>
        <button type="button" className={plain} disabled={step.kind === 'signing'} onClick={onCancel}>
          Cancel
        </button>
      </div>
    </div>
  )
}

function Result({ r, network }: { r: SentResponse; network: Network['name'] }) {
  const w = sentWords(r)
  return (
    <div role="status" className="flex flex-wrap items-center gap-2 text-sm" data-k="result" data-status={r.status}>
      <Badge health={w.health} label={w.text} />
      <a href={explorer('tx', r.signature, network)} target="_blank" rel="noreferrer" className="font-mono text-xs">
        {short(r.signature)}
      </a>
    </div>
  )
}

function LimitsEditor({ form, setForm, max }: { form: LimitsForm; setForm: (f: LimitsForm) => void; max: number }) {
  const set = (i: number, k: 'mint' | 'symbol' | 'amount', val: string) => setForm({ ...form, tokens: form.tokens.map((t, j) => (j === i ? { ...t, [k]: val } : t)) })
  return (
    <div className="flex min-w-0 flex-col gap-3 text-sm" data-k="limits-form">
      <div className="grid max-w-md grid-cols-2 gap-3">
        <label className="flex flex-col gap-1">
          <span className="text-muted">SOL out per window</span>
          <input inputMode="decimal" value={form.sol} onChange={(e) => setForm({ ...form, sol: e.target.value })} className={`${input} num font-mono`} aria-label="SOL out per window" />
        </label>
        <label className="flex flex-col gap-1">
          <span className="text-muted">Window (hours)</span>
          <input inputMode="decimal" value={form.hours} onChange={(e) => setForm({ ...form, hours: e.target.value })} className={`${input} num font-mono`} aria-label="Window in hours" />
        </label>
      </div>
      <div className="flex flex-col gap-2">
        <span className="text-muted">Tokens the brain may sell or spend, per window (up to {max})</span>
        {form.tokens.map((t, i) => (
          <div key={i} className="grid grid-cols-[1fr_auto] gap-2 sm:grid-cols-[minmax(0,3fr)_minmax(0,1fr)_minmax(0,1fr)_auto]" data-k="token-row">
            <input value={t.mint} onChange={(e) => set(i, 'mint', e.target.value)} placeholder="Mint address" className={`${input} col-span-2 font-mono text-xs sm:col-span-1`} aria-label={`Token ${i + 1} mint`} />
            <input value={t.symbol} onChange={(e) => set(i, 'symbol', e.target.value)} placeholder="Name" className={input} aria-label={`Token ${i + 1} name`} />
            <input inputMode="decimal" value={t.amount} onChange={(e) => set(i, 'amount', e.target.value)} placeholder="Amount" className={`${input} num font-mono`} aria-label={`Token ${i + 1} amount`} />
            <button type="button" className={`${plain} col-span-2 sm:col-span-1`} onClick={() => setForm({ ...form, tokens: form.tokens.filter((_, j) => j !== i) })} aria-label={`Remove token ${i + 1}`}>
              Remove
            </button>
          </div>
        ))}
        <div>
          <button type="button" className={plain} disabled={form.tokens.length >= max} onClick={() => setForm({ ...form, tokens: [...form.tokens, { mint: '', symbol: '', amount: '' }] })}>
            Add token
          </button>
        </div>
        <p className="text-xs text-muted">Swig refuses to let a token leave the wallet without a limit for it, so list the calibration tokens here before the calibration trades.</p>
      </div>
    </div>
  )
}

// ---- shadow mode ----

function ShadowPanel() {
  const s = usePoll(() => liveApi.shadow(168), 30_000)
  const r = s.data
  return (
    <Card
      title="Shadow mode"
      note="Paper decisions built as real transactions and simulated on mainnet. Nothing is signed or sent; no money moved."
      aside={<BasisTag basis="simulation" />}
      sources={['solana']}
    >
      {!r ? (
        s.error ? <Notice state="error">{cantLoad('the shadow report', s.error)}</Notice> : <Notice state="loading">Loading…</Notice>
      ) : (
        <ShadowBody r={r} />
      )}
    </Card>
  )
}

function ShadowBody({ r }: { r: ShadowReport }) {
  const st = r.state
  return (
    <>
      {st && (
        <Badge
          health={st.enabled ? 'good' : 'warning'}
          label={st.enabled ? `On: at most ${int(st.per_hour)} simulations an hour (${int(st.last_hour)} in the last hour)` : `Off: ${st.off_reason}`}
        />
      )}
      <div className="grid grid-cols-2 gap-3 lg:grid-cols-4" data-k="shadow-tiles">
        <StatTile label="Would succeed" value={<span data-k="success">{rate(r.success_rate)}</span>} note={`${int(r.ok)} of ${int(r.simulated)} simulated`} />
        <StatTile label="Shadowed" value={int(r.shadowed)} note={`last ${r.window_hours >= 48 ? `${Math.round(r.window_hours / 24)} days` : `${r.window_hours} h`}`} />
        <StatTile label="Paper and chain disagree" value={int(r.disagreements)} note="one filled, the other wouldn't" />
        <StatTile label="RPC calls" value={int(r.rpc_calls)} note="about a Helius credit each" />
      </div>
      <div className="scroll-x overflow-x-auto">
        <table className="w-full min-w-[26rem] text-sm" data-k="agreement">
          <caption className="pb-2 text-left text-xs text-muted">Where both filled: the program's own amounts against paper's, in bps of paper's.</caption>
          <thead className="text-left text-xs text-muted">
            <tr>
              <th className="py-1 pr-3 font-medium">Measure</th>
              <th className="py-1 pr-3 text-right font-medium">n</th>
              <th className="py-1 pr-3 text-right font-medium">p50</th>
              <th className="py-1 text-right font-medium">p90</th>
            </tr>
          </thead>
          <tbody className="num font-mono text-xs">
            {agreementRows(r).map((x) => (
              <tr key={x.label} className="border-t border-line">
                <td className="py-1.5 pr-3 font-sans text-sm">{x.label}</td>
                <td className="py-1.5 pr-3 text-right">{int(x.n)}</td>
                <td className="py-1.5 pr-3 text-right">{x.p50}</td>
                <td className="py-1.5 text-right">{x.p90}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <div className="grid gap-4 md:grid-cols-3">
        <Reasons title="Failures by reason" counts={r.failures} empty="No simulated failures." k="failures" />
        <Reasons title="Skipped by reason" counts={r.skipped} empty="Nothing skipped." k="skipped" />
        <Reasons title="Errors by reason" counts={r.errors} empty="No errors." k="errors" />
      </div>
      {r.recent.length > 0 && (
        <div className="scroll-x overflow-x-auto">
          <table className="w-full min-w-[34rem] text-sm" data-k="recent">
            <thead className="text-left text-xs text-muted">
              <tr>
                <th className="py-1 pr-3 font-medium">Time</th>
                <th className="py-1 pr-3 font-medium">Side</th>
                <th className="py-1 pr-3 font-medium">Outcome</th>
                <th className="py-1 pr-3 text-right font-medium">Paper out</th>
                <th className="py-1 pr-3 text-right font-medium">Chain out</th>
                <th className="py-1 text-right font-medium">Diff</th>
              </tr>
            </thead>
            <tbody>
              {r.recent.map((x) => (
                <tr key={`${x.intent}-${x.decided_us}`} className="border-t border-line">
                  <td className="num whitespace-nowrap py-1.5 pr-3 font-mono text-xs">{clock(new Date(x.simulated_at))}</td>
                  <td className="py-1.5 pr-3">{x.side}</td>
                  <td className="py-1.5 pr-3">
                    {x.outcome === 'ok' ? 'Would succeed' : x.outcome === 'failed' ? 'Would fail' : x.outcome === 'skipped' ? 'Skipped' : 'Error'}
                    {x.why && <span className="text-muted"> · {x.why}</span>}
                  </td>
                  <td className="num py-1.5 pr-3 text-right font-mono text-xs">{int(x.paper_out)}</td>
                  <td className="num py-1.5 pr-3 text-right font-mono text-xs">{x.sim_out == null ? '–' : int(x.sim_out)}</td>
                  <td className="num py-1.5 text-right font-mono text-xs">{bps(x.out_diff_bps)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      <p className="text-xs text-muted">{r.note} Amounts are raw units of the output token.</p>
    </>
  )
}

/** Counts by reason: one bar each, largest first, the count beside it. */
function Reasons({ title, counts, empty, k }: { title: string; counts: Record<string, number>; empty: string; k: string }) {
  const bars = reasonBars(counts)
  return (
    <div className="flex min-w-0 flex-col gap-2" data-k={k}>
      <h3 className="text-sm font-medium">{title}</h3>
      {bars.length === 0 ? (
        <p className="text-sm text-muted">{empty}</p>
      ) : (
        <ul className="flex flex-col gap-1.5">
          {bars.map((b) => (
            <li key={b.reason} className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-2 text-sm" title={`${b.reason}: ${int(b.count)}`}>
              <span className="truncate">{b.reason}</span>
              <span className="num font-mono text-xs" data-k="count">
                {int(b.count)}
              </span>
              <span className="col-span-2 h-1.5 rounded-full" style={{ width: `${Math.max(2, b.share * 100)}%`, background: 'var(--c-s1)' }} />
            </li>
          ))}
        </ul>
      )}
    </div>
  )
}

// ---- the calibration ledger ----

/** Pool names from the universe (instrument id → name); ids until it loads. */
function usePoolNames(): Map<number, { name: string; address: string }> {
  const u = usePoll(v1.universe, 60_000)
  return useMemo(() => {
    const m = new Map<number, { name: string; address: string }>()
    for (const p of u.data?.pools ?? []) m.set(p.instrument_id, { name: p.name ?? short(p.address), address: p.address })
    return m
  }, [u.data])
}

/** The gates before the calibration trades (read-only: nothing starts here). */
function GatesPanel() {
  const g = usePoll(liveApi.gates, 30_000)
  const v = g.data
  return (
    <Card title="Calibration gates" note="What must pass before the calibration trades can start. Starting them is the owner's, from the command line; this panel only reads.">
      {!v ? (
        g.error ? <Notice state="error">{cantLoad('the gates', g.error)}</Notice> : <Notice state="loading">Loading…</Notice>
      ) : (
        <>
          <ul className="flex flex-col gap-2 text-sm" data-k="gates">
            {v.gates.map((x) => (
              <li key={x.gate} data-gate={x.gate} data-pass={x.pass} className="flex flex-col gap-0.5">
                <Badge health={x.pass ? 'good' : 'critical'} label={`${GATE_NAMES[x.gate] ?? x.gate}: ${x.pass ? 'passes' : 'not yet'}`} />
                <span className="pl-6 text-xs text-muted">{x.detail}</span>
              </li>
            ))}
          </ul>
          <p className="text-xs text-muted">{v.all_pass ? 'Every gate passes. ' : ''}{v.note}</p>
        </>
      )}
    </Card>
  )
}

const GATE_NAMES: Record<string, string> = { live: 'Live trading', shadow: 'Shadow mode agrees', devnet: 'Devnet run' }

/** Live against paper per calibration trade, and the models the data supports. */
function CalibrationPanel() {
  const c = usePoll(() => liveApi.calibration(24 * 14), 30_000)
  const pools = usePoolNames()
  const l = c.data
  return (
    <Card
      title="Calibration ledger"
      note="Each tiny real trade beside the paper decision made at the same moment: how long it took to land, how far the price moved, what the network charged and what it made."
      aside={<BasisTag basis="live" />}
      sources={['solana', 'coingecko']}
    >
      {!l ? (
        c.error ? <Notice state="error">{cantLoad('the calibration ledger', c.error)}</Notice> : <Notice state="loading">Loading…</Notice>
      ) : (
        <LedgerBody l={l} pools={pools} />
      )}
    </Card>
  )
}

function LedgerBody({ l, pools }: { l: CalibrationLedger; pools: Map<number, { name: string; address: string }> }) {
  const s = ledgerSummary(l)
  const live = <BasisTag basis="live" />
  return (
    <>
      <div className="grid grid-cols-2 gap-3 lg:grid-cols-4" data-k="calibration-tiles">
        <StatTile label="Live entries filled" value={`${int(s.filled)} of ${int(s.attempted)}`} note={<>{int(s.notLanded)} never landed {live}</>} />
        <StatTile label="Landing p50" value={ms(s.landingP50)} note={<>p90 {ms(s.landingP90)} {live}</>} />
        <StatTile label="Network costs" value={feeAmount(s.networkLamports)} note={<>all live trades {live}</>} />
        <StatTile label="Shortfall, mean" value={signedSol(s.shortfallMean == null ? null : Math.round(s.shortfallMean))} note={<>live P&L less paper's {live}</>} />
      </div>
      {l.pairs.length === 0 ? (
        <Notice state="empty">
          No calibration trades yet. They start only when the owner runs <code className="font-mono text-xs">mb calibrate live</code> and every gate above passes.
        </Notice>
      ) : (
        <div className="scroll-x overflow-x-auto">
          <table className="w-full min-w-[52rem] text-sm" data-k="ledger">
            <caption className="pb-2 text-left text-xs text-muted">Live first, its paper twin beside it in grey. Every live figure is real money on chain.</caption>
            <thead className="text-left text-xs text-muted">
              <tr>
                <th className="py-1 pr-3 font-medium">Decided</th>
                <th className="py-1 pr-3 font-medium">Pool</th>
                <th className="py-1 pr-3 font-medium">Entry live / paper</th>
                <th className="py-1 pr-3 text-right font-medium">Landing</th>
                <th className="py-1 pr-3 text-right font-medium">Slippage</th>
                <th className="py-1 pr-3 text-right font-medium">Network</th>
                <th className="py-1 pr-3 text-right font-medium">P&L</th>
                <th className="py-1 pr-3 font-medium">Exit</th>
                <th className="py-1 text-right font-medium">Shortfall</th>
              </tr>
            </thead>
            <tbody>
              {l.pairs.map((p) => {
                const pool = p.pool == null ? null : pools.get(p.pool)
                return (
                  <tr key={`${p.decided_at}-${p.pool}`} className="border-t border-line align-top" data-pair={p.decided_at}>
                    <td className="num whitespace-nowrap py-1.5 pr-3 font-mono text-xs">{when(new Date(p.decided_at / 1000))}</td>
                    <td className="whitespace-nowrap py-1.5 pr-3">{pool ? <a href={`#/pool/${pool.address}`}>{pool.name}</a> : p.pool == null ? '–' : `#${p.pool}`}</td>
                    <td className="whitespace-nowrap py-1.5 pr-3" data-k="entry">
                      {entryWords(p.live)} <span className="text-muted">/ {entryWords(p.paper)}</span>
                    </td>
                    <Two a={ms(p.live.landing_us)} b={ms(p.paper.landing_us)} k="landing" />
                    <Two a={bps(p.live.slippage_bps)} b={bps(p.paper.slippage_bps)} k="slippage" />
                    <Two a={p.live.network_lamports == null ? '–' : feeAmount(p.live.network_lamports)} b={p.paper.network_lamports == null ? '–' : feeAmount(p.paper.network_lamports)} k="network" />
                    <Two a={signedSol(p.live.pnl_lamports)} b={signedSol(p.paper.pnl_lamports)} k="pnl" />
                    <td className="whitespace-nowrap py-1.5 pr-3 text-xs">{p.live.exit_reason ?? '–'}</td>
                    <td className="num py-1.5 text-right font-mono text-xs" data-k="shortfall">
                      {signedSol(p.shortfall_lamports)}
                    </td>
                  </tr>
                )
              })}
            </tbody>
          </table>
        </div>
      )}
      <div className="flex min-w-0 flex-col gap-2">
        <h3 className="flex items-center gap-2 text-sm font-medium">
          What the data supports so far {live}
        </h3>
        <table className="w-full max-w-3xl text-sm" data-k="fit">
          <tbody>
            {fitRows(l).map((r) => (
              <tr key={r.label} className="border-t border-line">
                <td className="whitespace-nowrap py-1.5 pr-3">{r.label}</td>
                <td className="num py-1.5 pr-3 text-right font-mono text-xs">{r.value}</td>
                <td className="py-1.5 text-xs text-muted">{r.from === 'data' ? 'measured' : 'pessimistic default: too few trades yet'}</td>
              </tr>
            ))}
          </tbody>
        </table>
        {l.fit.note.costs && <p className="text-xs text-muted">{l.fit.note.costs}.</p>}
        {l.load_with && <p className="break-all font-mono text-xs text-muted">{l.load_with}</p>}
      </div>
    </>
  )
}

/** A live figure and its paper twin's. */
function Two({ a, b, k }: { a: string; b: string; k: string }) {
  return (
    <td className="num whitespace-nowrap py-1.5 pr-3 text-right font-mono text-xs" data-k={k}>
      {a} <span className="text-muted">/ {b}</span>
    </td>
  )
}
