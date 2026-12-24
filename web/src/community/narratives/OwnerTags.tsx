// The owner's tag page (#/owner/tags): the narratives' one tag system. Big
// narratives (the seed list; the owner edits their words and colours, and
// can add one) and, under each, the cultural tags the model proposed. The
// owner renames (the address stays), edits a description and aliases,
// moves a cultural tag to another big narrative, merges one into another
// (its coins and names follow), retires and restores. First come the tags
// the model made that wait for review (hidden on the site until the owner
// shows one, or coins from enough creators with real buyers carry it), then
// the model's merge proposals to accept or dismiss. Every change goes through
// a styled dialog (never a browser one). The owner token is kept for this
// tab only and sent as a Bearer header, never a cookie. Labels and
// descriptions are drawn as React text.
import { useCallback, useEffect, useState, type ReactNode } from 'react'
import { Notice, PageHeader } from '../../components/ui'
import { OWNER_TOKEN_KEY } from '../developers/developers'
import { Section } from '../developers/parts'
import { Modal } from '../Modal'
import { input, plain, primary } from '../ui'
import { ACTION_WORDS, TagsError, colorOk, descriptionProblem, groups, labelProblem, mergeTargets, parseAliases, pendingTags, refused, tagsApi, type OwnerTag, type OwnerTags as Data, type Proposal } from './tags'

function readToken(): string {
  try {
    return sessionStorage.getItem(OWNER_TOKEN_KEY) ?? ''
  } catch {
    return ''
  }
}

type Dialog =
  | { kind: 'edit'; t: OwnerTag }
  | { kind: 'merge'; t: OwnerTag }
  | { kind: 'retire'; t: OwnerTag }
  | { kind: 'restore'; t: OwnerTag }
  | { kind: 'show'; t: OwnerTag }
  | { kind: 'accept'; p: Proposal }
  | { kind: 'dismiss'; p: Proposal }
  | { kind: 'add' }

const day = (ms: number) => (ms ? new Date(ms).toISOString().slice(0, 10) : '')

function Swatch({ color }: { color: string | null }) {
  return <span aria-hidden="true" className="inline-block h-2.5 w-2.5 shrink-0 rounded-full border border-line" style={{ background: color ?? 'transparent' }} />
}

export default function OwnerTags() {
  const [token, setToken] = useState(readToken)
  const [v, setV] = useState('')
  const [data, setData] = useState<Data | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [denied, setDenied] = useState(false)
  const [all, setAll] = useState(false)
  const [dialog, setDialog] = useState<Dialog | null>(null)
  const [done, setDone] = useState<string | null>(null)

  const load = useCallback(async () => {
    if (!token) return
    try {
      setData(await tagsApi.list(token))
      setError(null)
      setDenied(false)
    } catch (e) {
      if (refused(e)) setDenied(true)
      else setError(e instanceof TagsError ? e.message : 'The brain didn’t answer; it may be restarting.')
    }
  }, [token])
  useEffect(() => {
    const t = setTimeout(() => void load(), 0)
    return () => clearTimeout(t)
  }, [load])

  const save = (t: string) => {
    try {
      sessionStorage.setItem(OWNER_TOKEN_KEY, t)
    } catch {
      // Storage off: the token lasts until the page closes.
    }
    setToken(t)
  }

  const finish = async (words: string) => {
    setDialog(null)
    setDone(words)
    await load()
  }

  return (
    <div data-testid="owner-tags" className="flex flex-col gap-6">
      <PageHeader title="Narrative tags" note="The big narratives and the cultural tags under them. Rename, describe, merge or retire a tag; accept or dismiss the merges the model proposes. Nothing merges by itself. Owner only.">
        {token && !denied && data && (
          <div className="flex gap-2">
            <label className="flex items-center gap-2 text-sm text-muted">
              <input type="checkbox" checked={all} onChange={(e) => setAll(e.target.checked)} data-k="tags-all" />
              Show merged and retired
            </label>
            <button type="button" className={primary} onClick={() => setDialog({ kind: 'add' })} data-k="tags-add">
              Add a tag
            </button>
          </div>
        )}
      </PageHeader>
      {!token || denied ? (
        <Section title="Owner only">
          <form
            data-testid="owner-token-form"
            className="flex flex-wrap items-end gap-2"
            onSubmit={(e) => {
              e.preventDefault()
              if (v.trim()) save(v.trim())
            }}
          >
            <label className="flex min-w-0 flex-1 flex-col gap-1 text-sm">
              <span className="text-muted">{denied ? 'The owner token was not accepted. Try again:' : 'Enter the owner token to see the tags. It’s kept for this tab only.'}</span>
              <input type="password" autoComplete="off" value={v} onChange={(e) => setV(e.target.value)} className={`${input} font-mono`} placeholder="MB_OWNER_TOKEN" aria-label="Owner token" />
            </label>
            <button type="submit" className={primary} disabled={!v.trim()}>
              Show
            </button>
          </form>
        </Section>
      ) : error ? (
        <Section title="Narrative tags">
          <Notice state="error">{error}</Notice>
        </Section>
      ) : !data ? (
        <div data-state="loading" aria-label="Loading" className="h-48 rounded-[4px] bg-surface" />
      ) : (
        <>
          {done && (
            <p role="status" data-testid="tags-done" className="rounded-[3px] border border-line bg-surface px-3 py-2 text-sm">
              {done}
            </p>
          )}
          <Section
            title="Waiting for your review"
            note={`Cultural tags the model made from coins’ own words or outside trends. Each stays off the site until you show it${data.public_creators > 0 ? `, or until coins from ${data.public_creators} different creators with real buyers carry it` : ''}. Coins keep it meanwhile.`}
          >
            {pendingTags(data.tags).length === 0 ? (
              <Notice state="empty">Nothing waiting. New tags the model makes come here first.</Notice>
            ) : (
              <ul data-testid="tags-pending" className="flex flex-col divide-y divide-line">
                {pendingTags(data.tags).map((t) => (
                  <PendingRow key={t.slug} t={t} big={data.tags.find((b) => b.slug === t.parent)?.label ?? t.parent ?? ''} onDialog={setDialog} />
                ))}
              </ul>
            )}
          </Section>
          <Section title="Merges the model proposes" note="Two tags the model thinks name the same thing. Accepting moves the first tag’s coins and names into the second.">
            {data.proposals.length === 0 ? (
              <Notice state="empty">No merges proposed. The model looks once a day at the tags added that week.</Notice>
            ) : (
              <ul data-testid="tags-proposals" className="flex flex-col divide-y divide-line">
                {data.proposals.map((p) => (
                  <li key={p.id} data-proposal={p.id} className="flex flex-wrap items-baseline gap-x-3 gap-y-1 py-2 text-sm">
                    <span className="min-w-0 flex-1">
                      <b className="font-medium">{p.from_label}</b> into <b className="font-medium">{p.into_label}</b>
                      {p.why && <span className="text-muted"> · {p.why}</span>}
                    </span>
                    <button type="button" className={`${plain} px-2 py-0.5 text-xs`} onClick={() => setDialog({ kind: 'dismiss', p })} data-k="proposal-dismiss">
                      Dismiss
                    </button>
                    <button type="button" className={`${primary} px-2 py-0.5 text-xs`} onClick={() => setDialog({ kind: 'accept', p })} data-k="proposal-accept">
                      Merge
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </Section>
          {groups(data.tags, all).map(({ big, tags }) => (
            <Section
              key={big.slug}
              title={big.label}
              note={big.description}
              aside={
                <div className="flex items-center gap-3 text-sm text-muted">
                  <Swatch color={big.color} />
                  <span className="tabular-nums">{big.coins_7d} coins this week</span>
                  <button type="button" className={`${plain} px-2 py-0.5 text-xs`} onClick={() => setDialog({ kind: 'edit', t: big })} data-k="tag-edit" aria-label={`Edit ${big.label}`}>
                    Edit
                  </button>
                </div>
              }
            >
              {tags.length === 0 ? (
                <Notice state="empty">No cultural tags here yet: the model proposes them as it reads coins.</Notice>
              ) : (
                <ul data-big={big.slug} className="flex flex-col divide-y divide-line">
                  {tags.map((t) => (
                    <TagRow key={t.slug} t={t} onDialog={setDialog} />
                  ))}
                </ul>
              )}
            </Section>
          ))}
          <Section title="Latest changes">
            {data.history.length === 0 ? (
              <Notice state="empty">No changes yet.</Notice>
            ) : (
              <ul data-testid="tags-history" className="flex flex-col gap-1 text-sm">
                {data.history.slice(0, 20).map((h, i) => (
                  <li key={i} className="flex gap-3">
                    <span className="w-24 shrink-0 tabular-nums text-muted">{day(h.at)}</span>
                    <span className="min-w-0 flex-1">
                      {h.slug} {ACTION_WORDS[h.action] ?? h.action}
                    </span>
                    <span className="text-muted">by {h.by}</span>
                  </li>
                ))}
              </ul>
            )}
          </Section>
        </>
      )}
      {dialog && data && <Dialogs dialog={dialog} data={data} token={token} onClose={() => setDialog(null)} onDone={(w) => void finish(w)} />}
    </div>
  )
}

function PendingRow({ t, big, onDialog }: { t: OwnerTag; big: string; onDialog: (d: Dialog) => void }) {
  return (
    <li data-tag={t.slug} data-status="pending" className="flex flex-wrap items-baseline gap-x-3 gap-y-1 py-2 text-sm">
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="font-medium">
          {t.label} <span className="font-mono text-xs font-normal text-muted">{t.slug}</span>
        </span>
        {t.description && <span className="text-muted">{t.description}</span>}
        <span className="text-xs text-muted" data-k="pending-facts">
          Under {big} · {t.coins} coin{t.coins === 1 ? '' : 's'} · {t.creators} creator{t.creators === 1 ? '' : 's'} with real buyers · made {day(t.created_at)}
        </span>
      </span>
      <button type="button" className={`${plain} px-2 py-0.5 text-xs`} onClick={() => onDialog({ kind: 'edit', t })} data-k="tag-edit" aria-label={`Edit ${t.label}`}>
        Edit
      </button>
      <button type="button" className={`${plain} px-2 py-0.5 text-xs`} onClick={() => onDialog({ kind: 'merge', t })} data-k="tag-merge" aria-label={`Merge ${t.label}`}>
        Merge…
      </button>
      <button type="button" className={`${plain} px-2 py-0.5 text-xs`} onClick={() => onDialog({ kind: 'retire', t })} data-k="tag-retire" aria-label={`Retire ${t.label}`}>
        Retire
      </button>
      <button type="button" className={`${primary} px-2 py-0.5 text-xs`} onClick={() => onDialog({ kind: 'show', t })} data-k="tag-show" aria-label={`Show ${t.label}`}>
        Show
      </button>
    </li>
  )
}

function TagRow({ t, onDialog }: { t: OwnerTag; onDialog: (d: Dialog) => void }) {
  const status = t.status === 'merged' ? `merged into ${t.merged_into}` : t.status === 'retired' ? 'retired' : null
  return (
    <li data-tag={t.slug} data-status={t.status} className="flex flex-wrap items-baseline gap-x-3 gap-y-1 py-2 text-sm">
      <span className="flex min-w-0 flex-1 flex-col">
        <span className={status ? 'text-muted line-through' : 'font-medium'}>
          {t.label} <span className="font-mono text-xs font-normal text-muted">{t.slug}</span>
        </span>
        {t.description && <span className="text-muted">{t.description}</span>}
        {t.aliases.length > 0 && <span className="text-xs text-muted">Also: {t.aliases.join(', ')}</span>}
      </span>
      <span className="tabular-nums text-muted" title="Coins this week / in all">
        {t.coins_7d} / {t.coins}
      </span>
      {status ? (
        <span className="text-xs text-muted">{status}</span>
      ) : null}
      {t.status === 'active' && (
        <>
          <button type="button" className={`${plain} px-2 py-0.5 text-xs`} onClick={() => onDialog({ kind: 'edit', t })} data-k="tag-edit" aria-label={`Edit ${t.label}`}>
            Edit
          </button>
          <button type="button" className={`${plain} px-2 py-0.5 text-xs`} onClick={() => onDialog({ kind: 'merge', t })} data-k="tag-merge" aria-label={`Merge ${t.label}`}>
            Merge…
          </button>
          <button type="button" className={`${plain} px-2 py-0.5 text-xs`} onClick={() => onDialog({ kind: 'retire', t })} data-k="tag-retire" aria-label={`Retire ${t.label}`}>
            Retire
          </button>
        </>
      )}
      {t.status === 'retired' && (
        <button type="button" className={`${plain} px-2 py-0.5 text-xs`} onClick={() => onDialog({ kind: 'restore', t })} data-k="tag-restore" aria-label={`Restore ${t.label}`}>
          Restore
        </button>
      )}
    </li>
  )
}

function Field({ label, children, problem }: { label: string; children: ReactNode; problem?: string | null }) {
  return (
    <label className="flex flex-col gap-1 text-sm">
      <span className="text-muted">{label}</span>
      {children}
      {problem && (
        <span role="alert" className="text-xs" style={{ color: 'var(--st-critical)' }}>
          {problem}
        </span>
      )}
    </label>
  )
}

function Dialogs({ dialog, data, token, onClose, onDone }: { dialog: Dialog; data: Data; token: string; onClose: () => void; onDone: (words: string) => void }) {
  const t = 't' in dialog ? dialog.t : null
  const [label, setLabel] = useState(t?.label ?? '')
  const [description, setDescription] = useState(t?.description ?? '')
  const [aliases, setAliases] = useState(t?.aliases.join(', ') ?? '')
  const bigs = data.tags.filter((x) => x.kind === 'big' && x.status === 'active')
  const [parent, setParent] = useState(t?.parent ?? bigs[0]?.slug ?? '')
  const [color, setColor] = useState(t?.color ?? '#94a3b8')
  const [newBig, setNewBig] = useState(false)
  const targets = t ? mergeTargets(data.tags, t.slug) : []
  const [into, setInto] = useState(targets[0]?.slug ?? '')
  const [busy, setBusy] = useState(false)
  const [fail, setFail] = useState<string | null>(null)

  const run = async (f: () => Promise<unknown>, words: string) => {
    setBusy(true)
    setFail(null)
    try {
      await f()
      onDone(words)
    } catch (e) {
      setFail(e instanceof TagsError ? e.message : 'The brain didn’t answer; try again in a minute.')
    } finally {
      setBusy(false)
    }
  }
  const buttons = (go: () => void, verb: string, disabled = false) => (
    <div className="flex flex-wrap justify-end gap-2">
      <button type="button" className={plain} onClick={onClose}>
        Cancel
      </button>
      <button type="button" className={primary} disabled={busy || disabled} onClick={go} data-k="tags-confirm">
        {busy ? 'Saving…' : verb}
      </button>
    </div>
  )
  const failure = fail && (
    <p role="alert" data-testid="tags-fail" className="text-sm" style={{ color: 'var(--st-critical)' }}>
      {fail}
    </p>
  )

  if (dialog.kind === 'edit' && t) {
    const lp = labelProblem(label)
    const dp = descriptionProblem(description)
    const cp = t.kind === 'big' && !colorOk(color) ? 'A colour is #rrggbb.' : null
    return (
      <Modal open title={`Edit ${t.label}`} onClose={onClose}>
        <Field label="Label (the address stays the same)" problem={lp}>
          <input className={input} value={label} onChange={(e) => setLabel(e.target.value)} maxLength={40} aria-label="Label" />
        </Field>
        <Field label="Description (one line)" problem={dp}>
          <input className={input} value={description} onChange={(e) => setDescription(e.target.value)} aria-label="Description" />
        </Field>
        <Field label="Other names (commas between them)">
          <input className={input} value={aliases} onChange={(e) => setAliases(e.target.value)} aria-label="Other names" />
        </Field>
        {t.kind === 'culture' ? (
          <Field label="Big narrative">
            <select className={input} value={parent} onChange={(e) => setParent(e.target.value)} aria-label="Big narrative">
              {bigs.map((b) => (
                <option key={b.slug} value={b.slug}>
                  {b.label}
                </option>
              ))}
            </select>
          </Field>
        ) : (
          <Field label="Colour" problem={cp}>
            <input className={`${input} font-mono`} value={color} onChange={(e) => setColor(e.target.value)} aria-label="Colour" />
          </Field>
        )}
        {failure}
        {buttons(
          () => {
            const b: Parameters<typeof tagsApi.edit>[2] = {}
            if (label.trim() !== t.label) b.label = label.trim()
            if (description.trim() !== t.description) b.description = description.trim()
            const a = parseAliases(aliases)
            if (a.join('\u0000') !== t.aliases.join('\u0000')) b.aliases = a
            if (t.kind === 'culture' && parent !== t.parent) b.parent = parent
            if (t.kind === 'big' && color.trim().toLowerCase() !== t.color) b.color = color.trim().toLowerCase()
            void run(() => tagsApi.edit(token, t.slug, b), `${label.trim() || t.label} is saved.`)
          },
          'Save',
          !!(lp || dp || cp),
        )}
      </Modal>
    )
  }
  if (dialog.kind === 'merge' && t) {
    const target = targets.find((x) => x.slug === into)
    return (
      <Modal open title={`Merge ${t.label}`} onClose={onClose}>
        {targets.length === 0 ? (
          <p className="text-sm">There is no other active cultural tag to merge it into.</p>
        ) : (
          <>
            <Field label="Into">
              <select className={input} value={into} onChange={(e) => setInto(e.target.value)} aria-label="Merge into">
                {targets.map((x) => (
                  <option key={x.slug} value={x.slug}>
                    {x.label}
                  </option>
                ))}
              </select>
            </Field>
            <p className="text-sm text-muted">
              Its {t.coins} coin{t.coins === 1 ? '' : 's'} and its names move to {target?.label ?? 'that tag'}; its address then leads there. This can’t be undone from here.
            </p>
          </>
        )}
        {failure}
        {buttons(() => void run(() => tagsApi.merge(token, t.slug, into), `${t.label} is merged into ${target?.label ?? into}.`), 'Merge', !target)}
      </Modal>
    )
  }
  if ((dialog.kind === 'retire' || dialog.kind === 'restore') && t) {
    const retire = dialog.kind === 'retire'
    return (
      <Modal open title={retire ? `Retire ${t.label}?` : `Restore ${t.label}?`} onClose={onClose}>
        <p className="text-sm">{retire ? 'It is no longer given to coins or shown; its coins keep their big narrative. You can restore it later.' : 'It is shown again, on the coins it had.'}</p>
        {failure}
        {buttons(() => void run(() => (retire ? tagsApi.retire(token, t.slug) : tagsApi.restore(token, t.slug)), `${t.label} is ${retire ? 'retired' : 'restored'}.`), retire ? 'Retire' : 'Restore')}
      </Modal>
    )
  }
  if (dialog.kind === 'show' && t) {
    return (
      <Modal open title={`Show ${t.label}?`} onClose={onClose}>
        <p className="text-sm">It shows on its coins, on the narratives pages, on the Brain Cam and everywhere tags go. The model wrote its label and description from coins’ own words: edit them first if they say more than the theme.</p>
        {failure}
        {buttons(() => void run(() => tagsApi.show(token, t.slug), `${t.label} is shown.`), 'Show')}
      </Modal>
    )
  }
  if (dialog.kind === 'accept' || dialog.kind === 'dismiss') {
    const p = dialog.p
    const accept = dialog.kind === 'accept'
    return (
      <Modal open title={accept ? `Merge ${p.from_label} into ${p.into_label}?` : 'Dismiss this proposal?'} onClose={onClose}>
        <p className="text-sm">{accept ? `${p.from_label}'s coins and names move to ${p.into_label}.` : 'The two tags stay apart; the model won’t propose this pair again.'}</p>
        {failure}
        {buttons(() => void run(() => (accept ? tagsApi.accept(token, p.id) : tagsApi.dismiss(token, p.id)), accept ? `${p.from_label} is merged into ${p.into_label}.` : 'The proposal is dismissed.'), accept ? 'Merge' : 'Dismiss')}
      </Modal>
    )
  }
  // Add a tag.
  const lp = label ? labelProblem(label) : null
  const dp = descriptionProblem(description)
  const cp = newBig && !colorOk(color) ? 'A colour is #rrggbb.' : null
  return (
    <Modal open title="Add a tag" onClose={onClose}>
      <Field label="Label" problem={lp}>
        <input className={input} value={label} onChange={(e) => setLabel(e.target.value)} maxLength={40} aria-label="Label" />
      </Field>
      <Field label="Description (one line)" problem={dp}>
        <input className={input} value={description} onChange={(e) => setDescription(e.target.value)} aria-label="Description" />
      </Field>
      <label className="flex items-center gap-2 text-sm">
        <input type="checkbox" checked={newBig} onChange={(e) => setNewBig(e.target.checked)} aria-label="A new big narrative" />A new big narrative
      </label>
      {newBig ? (
        <Field label="Colour" problem={cp}>
          <input className={`${input} font-mono`} value={color} onChange={(e) => setColor(e.target.value)} aria-label="Colour" />
        </Field>
      ) : (
        <Field label="Big narrative">
          <select className={input} value={parent} onChange={(e) => setParent(e.target.value)} aria-label="Big narrative">
            {bigs.map((b) => (
              <option key={b.slug} value={b.slug}>
                {b.label}
              </option>
            ))}
          </select>
        </Field>
      )}
      {failure}
      {buttons(
        () => void run(() => tagsApi.create(token, { label: label.trim(), description: description.trim(), ...(newBig ? { color: color.trim().toLowerCase() } : { parent }) }), `${label.trim()} is added.`),
        'Add',
        !label.trim() || !!(lp || dp || cp),
      )}
    </Modal>
  )
}
