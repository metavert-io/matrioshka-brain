import { useEffect, useState, type FormEvent, type ReactNode } from 'react'
import { proofsApi } from '../api'
import { usePoll } from '../hooks'
import { Attribution, Badge, Notice, PageHeader, type Health, type Source } from '../components/ui'
import { cantLoad } from '../states'
import { int, short, when } from '../format'
import {
  KIND_NAMES,
  PUBLIC_RPC,
  check,
  checkChain,
  checklist,
  contentPreview,
  explorerUrl,
  fetchTx,
  hostOf,
  leavesUrl,
  parseRecord,
  recordName,
  type AnchorBatch,
  type AnchorState,
  type Anchors,
  type ChainTx,
  type CheckState,
  type Code,
  type Kind,
  type Outcome,
  type Proof,
  type ProofView,
} from '../proofs'
import { rpcAllowed } from '../community/rpcPolicy'
import { PROOFS_NOTE, RelayAsks, isRelay, relayFetch, relayWords, useRelayFor, verifiedLabel } from '../community/proofsVerify'
import { RpcNotAllowed } from '../community/RpcNotAllowed'

function Card({ title, note, children, sources, aside }: { title: string; note?: ReactNode; children: ReactNode; sources?: Source[]; aside?: ReactNode }) {
  return (
    <section aria-label={title} className="flex min-w-0 flex-col gap-3 rounded-[4px] border border-line bg-card p-5">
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

const btn = 'inline-flex min-h-11 items-center justify-center rounded-[3px] border px-4 text-sm transition-[transform,background-color] active:translate-y-px disabled:opacity-50'

/** A time the brain sent as RFC 3339 or Unix seconds. */
function toDate(t: string | number | null | undefined): Date | null {
  if (t == null) return null
  const d = typeof t === 'number' ? new Date(t * 1000) : new Date(t)
  return Number.isNaN(d.getTime()) ? null : d
}

const STATE_WORDS: Record<AnchorState['state'], [Health, string]> = {
  off: ['warning', 'Off'],
  waiting: ['good', 'On, between batches'],
  running: ['good', 'Sending a batch'],
  paused: ['warning', 'Paused'],
  failing: ['critical', 'Failing'],
}

const BATCH_WORDS: Record<AnchorBatch['state'], [Health, string]> = {
  landed: ['good', 'On Solana'],
  pending: ['serious', 'Waiting to land'],
  failed: ['critical', "Didn't land"],
}

const NETWORK_NAMES: Record<string, string> = { mainnet: 'Solana mainnet', devnet: 'Solana devnet', localnet: 'a local test chain' }
const networkName = (n: string) => NETWORK_NAMES[n] ?? n

/** What a batch holds, in words: "journal records 100–104 · memo 12". */
function holds(ranges: AnchorBatch['ranges']): string {
  const parts = (Object.keys(ranges) as Kind[])
    .filter((k) => ranges[k])
    .map((k) => {
      const [a, b] = ranges[k]!
      const names = KIND_NAMES[k] ?? [k, k]
      const sh = (x: string | number) => (String(x).length > 16 ? short(String(x)) : String(x))
      return String(a) === String(b) ? `${names[0]} ${sh(a)}` : `${names[1]} ${sh(a)}–${sh(b)}`
    })
  return parts.join(' · ') || '–'
}

export function Proofs({ record }: { record?: string }) {
  const anchors = usePoll(() => proofsApi.anchors(20), 30_000)
  const parsed = record ? parseRecord(record) : null
  return (
    <>
      <PageHeader
        title="Proofs"
        note={PROOFS_NOTE}
      />
      <Lookup key={`lookup:${record ?? ''}`} initial={parsed && 'record' in parsed ? parsed.record : (record ?? '')} />
      {parsed && 'error' in parsed && <Notice state="error">{parsed.error}</Notice>}
      {parsed && 'record' in parsed && (
        <RecordProof
          key={`proof:${parsed.record}`}
          record={parsed.record}
          published={anchors.data ? { key: anchors.data.anchor_key } : null}
          off={anchors.data?.state.state === 'off'}
        />
      )}
      <AnchorsCard data={anchors.data} error={anchors.error} />
    </>
  )
}

function Lookup({ initial }: { initial: string }) {
  const [text, setText] = useState(initial)
  const [error, setError] = useState<string | null>(null)
  const submit = (e: FormEvent) => {
    e.preventDefault()
    const p = parseRecord(text)
    if ('error' in p) return setError(p.error)
    setError(null)
    location.hash = `#/proofs/${p.record}`
  }
  return (
    <Card
      title="Check a record"
      note="A journal record's number (as in the Execution view), or policy:<hash>, model:<hash>, memo:<id>, proposal:<id>, or one of the brain's flags on a graduate: community:screen.<id> (its check) or community:take.<id>."
      sources={['coingecko', 'brain']}
    >
      <form onSubmit={submit} className="flex flex-wrap items-end gap-2" role="search" aria-label="Look up a record's proof">
        <label className="flex min-w-0 flex-1 basis-60 flex-col gap-1 text-sm">
          <span className="text-muted">Record</span>
          <input
            value={text}
            onChange={(e) => setText(e.target.value)}
            placeholder="5573391 or memo:12"
            autoComplete="off"
            spellCheck={false}
            className="min-h-11 w-full min-w-0 rounded-[3px] border border-line bg-bg px-3 font-mono text-sm"
          />
        </label>
        <button type="submit" className={`${btn} border-transparent bg-ink text-bg`}>
          Look up
        </button>
      </form>
      {error && (
        <p role="alert" className="text-sm" data-k="lookup-error">
          {error}
        </p>
      )}
    </Card>
  )
}

/** The anchor key `/api/anchors` publishes (null: that answer didn't come). */
type Published = { key: string | null } | null

function RecordProof({ record, published, off = false }: { record: string; published: Published; off?: boolean }) {
  // A batch given up is final: no need to keep asking.
  const v = usePoll(() => proofsApi.proof(record), 30_000, [record], (d) => d.state === 'failed')
  const name = recordName(record)
  if (!v.data)
    return v.error ? <Notice state="error">{cantLoad(`the proof of ${name}`, v.error)}</Notice> : <Notice state="loading">Loading the proof of {name}…</Notice>
  const view = v.data
  if (view.state === 'not_found' || !view.proof)
    return (
      <Card title={`Proof of ${name}`}>
        <Notice state="empty">
          {view.state === 'not_found'
            ? `The brain has no ${name}. Check the number or hash and try again.`
            : off
              ? 'Not yet sealed on Solana: anchoring is off on this site for now. The brain keeps the record as it was written; once anchoring is on, it goes into the next batch.'
              : `Not in a batch yet: the brain commits new records to Solana every few minutes. This page checks again by itself.`}
          {view.detail && <span className="block pt-1">{view.detail}</span>}
        </Notice>
      </Card>
    )
  return <ProofDetail view={view} proof={view.proof} published={published} key={`${view.proof.leaf}-${view.proof.landing?.signature ?? ''}`} />
}

/** Field: a label and its value, stacked on a phone, side by side on a desktop. */
function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="grid grid-cols-1 gap-1 border-t border-line py-2 sm:grid-cols-[9rem_1fr] sm:gap-4">
      <dt className="text-sm text-muted">{label}</dt>
      <dd className="min-w-0 text-sm">{children}</dd>
    </div>
  )
}

const Hash = ({ h, k }: { h: string; k?: string }) => (
  <span className="break-all font-mono text-xs" data-k={k}>
    {h}
  </span>
)

function ProofDetail({ view, proof, published }: { view: ProofView; proof: Proof; published: Published }) {
  const name = recordName(view.record)
  const preview = contentPreview(proof.content)
  const landed = proof.landing ?? null
  const failed = view.state === 'failed'
  // What Solana said about the transaction, once fetched: its slot and
  // time are shown, never the brain's.
  const [chain, setChain] = useState<ChainTx | null>(null)
  const at = toDate(chain?.block_time ?? null)
  const aside = failed ? (
    <Badge health="critical" label="Given up before it landed" />
  ) : !landed ? (
    <Badge health="serious" label="Waiting to land on Solana" />
  ) : chain ? (
    <Badge health="good" label={at ? `On Solana since ${when(at)}` : 'On Solana'} />
  ) : (
    <Badge health="good" label="Sent to Solana (verify to read when)" />
  )
  const keyNote =
    published == null
      ? 'as the brain gave it with this proof'
      : published.key === proof.anchor_key
        ? 'the key this brain publishes'
        : published.key
          ? `not the key this brain publishes now (${short(published.key)}): an earlier key, or not this brain’s`
          : 'as the brain gave it; it publishes no key now'
  return (
    <Card title={`Proof of ${name}`} note="What was committed, and the chain of fingerprints from it up to the batch whose root went on Solana." aside={aside}>
      {view.current_matches === false && (
        <p className="text-sm" data-k="current">
          <Badge health="critical" label="The record as the brain holds it now differs from what was committed." /> The proof below is of the committed version.
        </p>
      )}
      {view.current_matches === true && (
        <p className="text-sm" data-k="current">
          <Badge health="good" label="The record as the brain holds it now is the same as what was committed." />
        </p>
      )}
      <dl className="flex flex-col">
        <Field label="Record">
          <span className="font-mono text-xs">
            {proof.kind}:{proof.ref}
          </span>
          {preview && (
            <details className="mt-1">
              <summary className="min-h-8 cursor-pointer text-sm">
                What was committed ({int(preview.bytes)} bytes{preview.kind === 'binary' ? ', the engine journal’s own bytes' : ''})
              </summary>
              <pre className="mt-1 max-h-64 overflow-auto whitespace-pre-wrap break-all rounded-[3px] bg-surface p-2 font-mono text-xs" data-k="content">
                {preview.text}
              </pre>
            </details>
          )}
        </Field>
        <Field label="Fingerprint">
          <Hash h={proof.leaf} k="leaf" />
        </Field>
        <Field label={`Path (${proof.path.length} ${proof.path.length === 1 ? 'step' : 'steps'})`}>
          {proof.path.length === 0 ? (
            <span className="text-muted">None: the record is the batch's only one, so its fingerprint is the root.</span>
          ) : (
            <ol className="flex flex-col gap-1" data-k="path">
              {proof.path.map((s, i) => (
                <li key={i} className="flex gap-2">
                  <span className="w-10 shrink-0 text-xs text-muted">{s.side === 'left' ? 'left' : 'right'}</span>
                  <Hash h={s.hash} />
                </li>
              ))}
            </ol>
          )}
        </Field>
        <Field label="Root">
          <Hash h={proof.root} k="root" />
        </Field>
        <Field label="Batch">
          <span>
            Batch {proof.batch}: record {int(proof.index + 1)} of {int(proof.count)}
          </span>
          <span className="block break-all font-mono text-xs text-muted" data-k="memo">
            {proof.memo}
          </span>
        </Field>
        <Field label="Anchor key">
          <span className="break-all font-mono text-xs" data-k="proof-key">
            {proof.anchor_key}
          </span>
          <span className="block text-xs text-muted" data-k="key-note" data-key-match={published?.key === proof.anchor_key ? 'yes' : published ? 'no' : 'unknown'}>
            The transaction’s only signer: {keyNote}.
          </span>
        </Field>
        <Field label="Transaction">
          {landed ? (
            <>
              <a href={view.explorer ?? explorerUrl('tx', landed.signature, proof.network)} target="_blank" rel="noreferrer" className="break-all font-mono text-xs">
                {landed.signature}
              </a>
              <span className="block text-xs text-muted" data-k="chain-landing">
                {chain
                  ? `${networkName(proof.network)}, slot ${chain.slot != null ? int(chain.slot) : 'unknown'}${at ? `, ${when(at)}` : ''}, as Solana reports it`
                  : `${networkName(proof.network)}: its slot and time are read from Solana when you verify it below`}
              </span>
            </>
          ) : failed ? (
            <span className="text-muted" data-k="given-up">
              The owner gave this batch up before it landed: it is not on Solana, so there is nothing there to check.
            </span>
          ) : (
            <span className="text-muted">Not on Solana yet: the batch is written and is being sent. This page checks again by itself.</span>
          )}
        </Field>
      </dl>
      <Verify proof={proof} currentMatches={view.current_matches} failed={failed} onTx={setChain} />
    </Card>
  )
}

/** What each failure means, for an owner. */
const PLAIN: Record<Code, string> = {
  format: "the proof isn't one this page can read",
  content: "the record's bytes in the proof are damaged",
  leaf: 'the record differs from what was committed',
  path: "the record's fingerprint doesn't lead to the batch's root",
  memo: "the batch's note doesn't name this root",
  not_landed: "the batch hasn't landed on Solana yet",
  tx_failed: 'the transaction failed on Solana',
  signer: "the transaction wasn't signed by this brain's anchor key",
  chain_memo: "the transaction on Solana doesn't carry this batch's note",
  landing: 'the slot or time the proof gives is not the one Solana reports',
}

const ICON: Record<CheckState, Health> = { pass: 'good', fail: 'critical', waiting: 'serious', not_run: 'warning' }
const STATE_LABEL: Record<CheckState, string> = { pass: 'passed', fail: 'failed', waiting: 'checking', not_run: 'not checked yet' }

function Verify({
  proof,
  currentMatches,
  failed,
  onTx,
}: {
  proof: Proof
  currentMatches: boolean | null
  failed: boolean
  onTx: (tx: ChainTx) => void
}) {
  const [offline, setOffline] = useState<Outcome | null>(null)
  const [chain, setChain] = useState<Outcome | 'fetching' | Error | null>(null)
  const [rpc, setRpc] = useState('')
  useEffect(() => {
    let live = true
    void check(proof).then((o) => live && setOffline(o))
    return () => {
      live = false
    }
  }, [proof])
  const landed = proof.landing ?? null
  const relay = useRelayFor(proof.network)
  const defaultRpc = relay ?? PUBLIC_RPC[proof.network]
  const url = rpc.trim() || defaultRpc
  // The community edition's CSP lets the browser ask only some RPCs: another is never tried.
  const blocked = !!url && !rpcAllowed(url, location.origin)
  const verify = async () => {
    if (!landed || !url || blocked) return
    setChain('fetching')
    try {
      const tx = await fetchTx(url, landed.signature, isRelay(url) ? relayFetch : fetch)
      if (!tx) return setChain(new Error(relayWords(`${hostOf(url)} doesn't know this transaction (yet). Try again in a minute, or another RPC.`, url)))
      onTx(tx)
      setChain(await checkChain(proof, tx))
    } catch (e) {
      setChain(new Error(relayWords(e instanceof Error ? e.message : String(e), url)))
    }
  }
  const rows = checklist(offline, chain)
  const checked: 'verified' | 'not_verified' | null =
    offline && !offline.ok ? 'not_verified' : chain && chain !== 'fetching' && !(chain instanceof Error) ? (chain.ok ? 'verified' : 'not_verified') : null
  // As `mb verify` and verify_anchor.py: the proof holds, but the record
  // the brain holds now isn't what was committed.
  const changed = checked === 'verified' && currentMatches === false
  const verdict = changed ? 'not_verified' : checked
  const failure = offline && !offline.ok ? offline : chain && chain !== 'fetching' && !(chain instanceof Error) && !chain.ok ? chain : null
  return (
    <section aria-label="Verify on Solana" className="flex flex-col gap-3 border-t border-line pt-3">
      <h3 className="text-base font-medium">Verify on Solana</h3>
      <ol className="flex flex-col gap-1.5" data-k="checks">
        {rows.map((r) => (
          <li key={r.id} data-check={r.id} data-state-check={r.state}>
            <Badge health={ICON[r.state]} label={`${r.label} (${STATE_LABEL[r.state]})`} />
          </li>
        ))}
      </ol>
      {verdict === 'verified' && (
        <p data-verify="verified" className="text-sm font-medium">
          <Badge health="good" label={verifiedLabel(proof.batch, isRelay(url))} />
        </p>
      )}
      {verdict === 'not_verified' && failure && !failure.ok && (
        <p data-verify="not_verified" data-code={failure.code} className="text-sm font-medium">
          <Badge health="critical" label={`Not verified: ${PLAIN[failure.code]}.`} />
        </p>
      )}
      {changed && (
        <p data-verify="not_verified" data-code="changed" className="text-sm font-medium">
          <Badge health="critical" label="Not verified: the record has changed since it was committed." />
          <span className="block pt-1 text-xs text-muted">The proof holds for what was committed in batch {proof.batch}; the brain’s copy now differs from it.</span>
        </p>
      )}
      {chain instanceof Error && (
        <p data-verify="unreachable" className="text-sm">
          <Badge health="serious" label={`Couldn't check on Solana: ${chain.message}`} />
        </p>
      )}
      {offline?.ok && !landed && !failed && <p className="text-sm text-muted">The checks that need Solana run once the batch lands.</p>}
      {offline?.ok && failed && (
        <p className="text-sm text-muted" data-k="failed-note">
          This batch was given up before it landed, so there is nothing on Solana to check.
        </p>
      )}
      {offline?.ok && landed && !defaultRpc && !rpc.trim() && (
        <p className="text-sm text-muted">This proof is on {networkName(proof.network)}, which has no public RPC: give one below.</p>
      )}
      {offline?.ok && landed && (
        <div className="flex flex-col gap-2">
          <div className="flex flex-wrap items-center gap-3">
            <button type="button" className={`${btn} border-transparent bg-ink text-bg`} onClick={() => void verify()} disabled={chain === 'fetching' || !url || blocked}>
              {chain === 'fetching' ? 'Checking…' : chain ? 'Check again' : 'Verify on Solana'}
            </button>
            {url && !blocked && (
              isRelay(url) ? <RelayAsks signature={landed.signature} network={proof.network} /> : <span className="text-xs text-muted">
                Asks {hostOf(url)} for transaction {short(landed.signature)}, straight from your browser.
              </span>
            )}
          </div>
          {blocked && <RpcNotAllowed />}
          <details className="text-sm">
            <summary className="min-h-8 cursor-pointer text-muted">Use another Solana RPC</summary>
            <label className="mt-1 flex flex-col gap-1">
              <span className="text-xs text-muted">RPC address (left empty: {defaultRpc ? hostOf(defaultRpc) : 'none'})</span>
              <input
                value={rpc}
                onChange={(e) => setRpc(e.target.value)}
                placeholder={defaultRpc ?? 'https://…'}
                autoComplete="off"
                spellCheck={false}
                className="min-h-11 w-full min-w-0 rounded-[3px] border border-line bg-bg px-3 font-mono text-sm"
              />
            </label>
          </details>
        </div>
      )}
    </section>
  )
}

function AnchorsCard({ data, error }: { data: Anchors | null; error: string | null }) {
  const st = data?.state
  const [health, words]: [Health, string] = st ? (STATE_WORDS[st.state] ?? ['warning', st.state]) : ['warning', '']
  const balance = st?.balance_lamports
  return (
    <Card
      title="Recent batches"
      note="Each batch is one small Solana transaction whose note carries the root of every record in it. Anyone can read it on Solana Explorer, download every record in it with its path to the root, and rebuild the root (scripts/verify_anchor.py --batch <id>)."
      sources={['brain']}
    >
      {!data ? (
        error ? (
          <Notice state="error">{cantLoad('the batches', error)}</Notice>
        ) : (
          <Notice state="loading">Loading the batches…</Notice>
        )
      ) : (
        <>
          <dl className="grid grid-cols-1 gap-x-6 gap-y-2 text-sm sm:grid-cols-2 lg:grid-cols-4" data-k="anchoring">
            <div className="min-w-0">
              <dt className="text-muted">Committing</dt>
              <dd>
                <Badge health={health} label={words} />
                {st?.detail && <span className="block text-xs text-muted">{st.detail}</span>}
              </dd>
            </div>
            <div className="min-w-0">
              <dt className="text-muted">Network</dt>
              <dd>{networkName(data.network)}</dd>
            </div>
            <div className="min-w-0">
              <dt className="text-muted">Anchor key (the only signer)</dt>
              <dd>
                {data.anchor_key ? (
                  <a href={explorerUrl('address', data.anchor_key, data.network)} target="_blank" rel="noreferrer" className="break-all font-mono text-xs" data-k="anchor-key">
                    {data.anchor_key}
                  </a>
                ) : (
                  <span className="text-muted">None set up yet</span>
                )}
                {data.anchor_key && data.anchor_key_pinned && (
                  <span className="block text-xs text-muted" data-k="anchor-key-pinned">
                    Pinned in this site’s settings: anchoring refuses any other key. Keep your own copy and check proofs against it (scripts/verify_anchor.py --anchor-key).
                  </span>
                )}
                {balance != null && <span className="block text-xs text-muted">{(balance / 1e9).toFixed(4)} SOL left for fees</span>}
              </dd>
            </div>
            <div className="min-w-0">
              <dt className="text-muted">Waiting for the next batch</dt>
              <dd className="num">{int(data.pending_leaves)} records</dd>
            </div>
          </dl>
          {data.batches.length === 0 ? (
            <Notice state="empty">
              Nothing has been committed to Solana yet. Once the owner turns committing on and funds the anchor key, a batch goes out every few minutes with every
              new record in it.
            </Notice>
          ) : (
            <div className="scroll-x overflow-x-auto">
              <table className="w-full min-w-[50rem] text-sm">
                <thead className="text-left text-xs text-muted">
                  <tr>
                    <th className="py-1.5 pr-3 font-medium">Time</th>
                    <th className="py-1.5 pr-3 text-right font-medium">Batch</th>
                    <th className="py-1.5 pr-3 font-medium">Root</th>
                    <th className="py-1.5 pr-3 text-right font-medium">Records</th>
                    <th className="py-1.5 pr-3 font-medium">What</th>
                    <th className="py-1.5 pr-3 font-medium">State</th>
                    <th className="py-1.5 pr-3 font-medium">On Explorer</th>
                    <th className="py-1.5 font-medium">Every record</th>
                  </tr>
                </thead>
                <tbody>
                  {data.batches.map((b) => {
                    const at = toDate(b.block_time) ?? toDate(b.created_at)
                    const [h, w]: [Health, string] = BATCH_WORDS[b.state] ?? ['warning', b.state]
                    return (
                      <tr key={b.id} data-batch={b.id} className="border-t border-line align-top">
                        <td className="num whitespace-nowrap py-1.5 pr-3 font-mono text-xs leading-8">{at ? when(at) : '–'}</td>
                        <td className="num py-1.5 pr-3 text-right font-mono text-xs leading-8">{b.id}</td>
                        <td className="whitespace-nowrap py-1.5 pr-3 font-mono text-xs leading-8" title={b.root}>
                          {short(b.root)}
                        </td>
                        <td className="num py-1.5 pr-3 text-right font-mono text-xs leading-8">{int(b.count)}</td>
                        <td className="py-1.5 pr-3 text-xs leading-8">{holds(b.ranges)}</td>
                        <td className="whitespace-nowrap py-1.5 pr-3 leading-8">
                          <Badge health={h} label={w} />
                        </td>
                        <td className="whitespace-nowrap py-1.5 pr-3">
                          {b.explorer ? (
                            <a href={b.explorer} target="_blank" rel="noreferrer" className="inline-flex min-h-8 items-center text-xs">
                              View transaction
                            </a>
                          ) : (
                            <span className="text-xs leading-8 text-muted">not yet</span>
                          )}
                        </td>
                        <td className="whitespace-nowrap py-1.5">
                          <a href={leavesUrl(b.id)} target="_blank" rel="noreferrer" className="inline-flex min-h-8 items-center text-xs" data-k="leaves">
                            Leaves (JSON)
                          </a>
                        </td>
                      </tr>
                    )
                  })}
                </tbody>
              </table>
            </div>
          )}
        </>
      )}
    </Card>
  )
}
