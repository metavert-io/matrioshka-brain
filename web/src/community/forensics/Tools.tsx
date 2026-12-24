// Wallet Forensics' tools (#/forensics/tools), everything the map page leaves
// out: the group scanner, looking up a wallet, checking two wallets together,
// the latest run in one line, and how it works with the validation report.
import { useState } from 'react'
import { Attribution, Notice, PageHeader } from '../../components/ui'
import { Section } from '../developers/parts'
import { input, plain, primary, Tag } from '../ui'
import {
  API,
  channelLabel,
  coinHref,
  isAddress,
  methodsOf,
  pairHref,
  pairOf,
  pairPath,
  pctWords,
  plural,
  roleLabel,
  rolesLeftOut,
  settle,
  sortedLinks,
  typeLabel,
  typeRateWords,
  verdictWords,
  walletHref,
  wrongCount,
  type Methods,
  type Pair,
  type Validation,
} from './forensics'
import { useAnswer } from './useAnswer'
import { CopyLink } from './CopyLink'
import { Back } from './page'
import { GroupChip } from './controls'
import { PairProof } from './proof'
import { Scanner } from './Scanner'

const NOT_OWNERSHIP =
  'Wallets that buy or sell at the same moments may belong to different people using the same trading app or reacting to the same post. The brain says one operator only when a paper trail backs it: one wallet funding another, transfers between them, a transaction both signed, or a lookup table one of them controls. No rankings of wallets, no lists to copy, no alerts that follow a wallet: only what the chain shows, with what else could explain it.'

function Lookup({ pair: asked }: { pair: [string, string] | null }) {
  const [v, setV] = useState('')
  const [a, setA] = useState(asked?.[0] ?? '')
  const [b, setB] = useState(asked?.[1] ?? '')
  const ok = isAddress(v.trim())
  const pairOk = isAddress(a.trim()) && isAddress(b.trim()) && a.trim() !== b.trim()
  const got = useAnswer<Pair>(asked && pairPath(...asked), pairOf)
  return (
    <Section title="Look something up" note="Any wallet or coin. Everything here is public chain data.">
      <form
        className="flex flex-wrap items-center gap-2"
        onSubmit={(e) => {
          e.preventDefault()
          if (ok) location.hash = walletHref(v.trim())
        }}
      >
        <label className="sr-only" htmlFor="forensics-address">
          A wallet’s or a coin’s address
        </label>
        <input id="forensics-address" className={`${input} max-w-[32rem] flex-1`} placeholder="A wallet’s or a coin’s address" value={v} onChange={(e) => setV(e.target.value)} spellCheck={false} autoComplete="off" />
        <button type="submit" className={primary} disabled={!ok}>
          Wallet
        </button>
        <button type="button" className={plain} disabled={!ok} onClick={() => (location.hash = coinHref(v.trim()))}>
          Coin
        </button>
      </form>
      <form
        className="flex flex-wrap items-center gap-2"
        aria-label="Do these wallets move together?"
        onSubmit={(e) => {
          e.preventDefault()
          if (pairOk) settle(pairHref(a.trim(), b.trim()))
        }}
      >
        <span className="basis-full text-sm font-medium">Do these wallets move together?</span>
        <input aria-label="First wallet" className={`${input} min-w-[12rem] flex-1`} placeholder="First wallet" value={a} onChange={(e) => setA(e.target.value)} spellCheck={false} autoComplete="off" />
        <input aria-label="Second wallet" className={`${input} min-w-[12rem] flex-1`} placeholder="Second wallet" value={b} onChange={(e) => setB(e.target.value)} spellCheck={false} autoComplete="off" />
        <button type="submit" className={plain} disabled={!pairOk}>
          Check
        </button>
      </form>
      {asked && !got && <Notice state="loading">Reading the links between them…</Notice>}
      {got?.kind === 'error' && <Notice state="error">{got.words}</Notice>}
      {got?.kind === 'none' && <Notice state="empty">{got.words}</Notice>}
      {got?.kind === 'ok' && (
        <div data-testid="forensics-pair" data-verdict={got.v.verdict} className="flex flex-col gap-2">
          <p className="flex flex-wrap items-baseline gap-x-3 font-medium">
            {got.v.headline} {asked && <CopyLink href={pairHref(...asked)} />}
          </p>
          {got.v.links.length > 0 && <PairProof links={sortedLinks(got.v.links)} />}
          {got.v.groups.length > 0 && (
            <div className="flex flex-wrap gap-2" data-testid="forensics-pair-groups">
              {got.v.groups.map((g) => (
                <GroupChip key={g.id} g={g} />
              ))}
            </div>
          )}
          {got.v.notes
            .filter((n) => !/coordination, not ownership/i.test(n))
            .map((n) => (
              <p key={n} className="text-xs text-muted">
                {n}
              </p>
            ))}
        </div>
      )}
    </Section>
  )
}

/** The latest run in one line. */
function RunLine({ m }: { m: Methods | null }) {
  const s = m?.summary
  if (!s) return null
  const parts = [
    `${plural(s.coins, 'graduate')} read${s.missingWindows > 0 ? ` (${plural(s.missingWindows, 'window')} missing)` : ''}`,
    `${plural(s.wallets, 'wallet')} seen in their early windows`,
    `${plural(s.ownershipGroups, 'group')} with a paper trail`,
    s.coordinationGroups != null ? `${plural(s.coordinationGroups, 'group')} moving together` : 'moving together: being validated',
  ]
  return (
    <section aria-label="The latest run" data-testid="forensics-run" className="flex flex-col gap-1 text-sm">
      <p className="flex flex-wrap gap-x-2 gap-y-1">
        <span className="font-medium">The latest run:</span>
        {parts.map((p, i) => (
          <span key={p} className={i ? 'text-muted' : ''}>
            {i ? '· ' : ''}
            {p}
          </span>
        ))}
      </p>
      {s.collapseAlarm && <p className="text-xs text-muted">The latest run raised its collapse alarm (links joining most wallets into one): new groups are checked before they are trusted.</p>}
    </section>
  )
}

export function Tools({ pair, scan }: { pair: [string, string] | null; scan: string }) {
  const got = useAnswer<Methods>(API, methodsOf)
  return (
    <>
      <PageHeader title="Search and methods" note="Every group the brain found, two wallets side by side, and how each finding is made and checked.">
        <Back />
      </PageHeader>
      <RunLine m={got?.kind === 'ok' ? got.v : null} />
      <Lookup key={pair?.join()} pair={pair} />
      <Scanner part={scan} />
      <section aria-label="How it works" data-testid="forensics-how" className="flex flex-col gap-4">
        <h2 className="text-lg font-medium">How it works, and how well it works</h2>
        <p className="max-w-[80ch] text-sm">{NOT_OWNERSHIP}</p>
        {!got ? <div data-state="loading" aria-label="Loading" className="h-40 rounded-[4px] bg-surface" /> : got.kind !== 'ok' ? <Notice state="error">{got.words}</Notice> : <MethodsBody m={got.v} />}
      </section>
    </>
  )
}

/** How it works: the wallets left out, the method cards with every link type, and the validation report. */
function MethodsBody({ m }: { m: Methods }) {
  const s = m.summary
  const roles = rolesLeftOut(s?.roles ?? [])
  return (
    <>
      {s && s.roles.length > 0 && (
        <Section title="Left out before any statistic" note="Wallets whose trading would make unrelated wallets look coordinated: they are tagged with the numbers that showed it and kept out of the behaviour tests.">
          <ul className="flex flex-wrap gap-2" data-testid="methods-left-out">
            {roles.out.map((r) => (
              <li key={r.role}>
                <Tag>
                  {roleLabel(r.role)}: {r.wallets.toLocaleString('en-US')}
                </Tag>
              </li>
            ))}
          </ul>
          {roles.kept.length > 0 && (
            <p className="text-xs text-muted" data-testid="methods-kept">
              Tagged but kept in the tests, their links only capped: {roles.kept.map((r) => `${roleLabel(r.role)}: ${r.wallets.toLocaleString('en-US')}`).join(', ')}.
            </p>
          )}
          {s.collapseAlarm && <p className="text-sm">The latest run raised its collapse alarm (links joining most wallets into one): new groups are checked before they are trusted.</p>}
        </Section>
      )}
      <Section title="The methods, and how each is checked" note={m.behaviour.bar}>
        <div className="grid gap-3 md:grid-cols-2" data-testid="forensics-methods">
          {m.methods.map((c) => (
            <article key={c.method} data-method={c.method} className="flex flex-col gap-1.5 rounded-[4px] border border-line p-3">
              <div className="flex flex-wrap items-baseline justify-between gap-2">
                <h3 className="font-medium">{c.title}</h3>
                <span className="text-xs text-muted">Error rate: {c.errorRate}</span>
              </div>
              <p>{c.does}</p>
              <p className="text-xs text-muted">Checked: {c.checked}</p>
              <p className="text-xs text-muted">Can mislead: {c.fails}</p>
            </article>
          ))}
        </div>
        <details>
          <summary className="cursor-pointer text-muted">Every link type ({m.types.length})</summary>
          <div className="scroll-x mt-2 overflow-x-auto">
            <table className="w-full min-w-[40rem] text-sm">
              <thead className="text-left text-xs text-muted">
                <tr>
                  <th className="py-1 pr-3 font-normal">Link</th>
                  <th className="py-1 pr-3 font-normal">Kind</th>
                  <th className="py-1 pr-3 font-normal">What it means</th>
                  <th className="py-1 pr-3 font-normal">Could also be</th>
                  <th className="py-1 font-normal">Error rate</th>
                </tr>
              </thead>
              <tbody>
                {m.types.map((t) => (
                  <tr key={t.type} className="border-t border-line/60 align-top">
                    <td className="py-1 pr-3">{typeLabel(t.type)}</td>
                    <td className="py-1 pr-3 whitespace-nowrap">{channelLabel(t.channel)}</td>
                    <td className="py-1 pr-3">{t.about}</td>
                    <td className="py-1 pr-3 text-muted">{t.alternative}</td>
                    <td className="py-1 text-muted" data-testid="type-rate">
                      {typeRateWords(t)}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </details>
        {m.notes
          .filter((n) => !/coordination, not ownership/i.test(n))
          .map((n) => (
            <p key={n} className="text-xs text-muted">
              {n}
            </p>
          ))}
        <div className="flex flex-wrap items-center justify-between gap-2">
          <Attribution sources={['solana']} />
          <a href={API} target="_blank" rel="noreferrer" className="text-xs">
            The methods (ownership/2, JSON)
          </a>
        </div>
      </Section>
      <ValidationSection v={m.validation} />
    </>
  )
}

const dateWords = (iso: string) => {
  const d = new Date(iso)
  return Number.isNaN(d.getTime()) ? iso : d.toISOString().slice(0, 10)
}

/** The latest validation report: when and on what it was measured, each
 * behavioural link type's measured precision and recall, whether the kinds of
 * evidence are independent, the pairwise model, and what went wrong (without
 * wallets). */
function ValidationSection({ v }: { v: Validation | null }) {
  const title = 'How well it works: the validation report'
  if (!v)
    return (
      <Section title={title}>
        <div data-testid="forensics-validation" data-state="none">
          <Notice state="empty">No validation pass has run yet: every behavioural link is “not yet measured” and stays off the public pages.</Notice>
        </div>
      </Section>
    )
  const note = `Measured ${dateWords(v.measuredAt)}${v.days != null ? ` on ${v.graduates.all.toLocaleString('en-US')} graduates over ${v.days.toFixed(0)} days` : ''}: behaviour computed with every funding-derived input hidden, on the later half of the graduates, and checked against pairs a paper trail joins.`
  const cells = v.cells.filter((c) => c.flagged > 0)
  return (
    <Section title={title} note={note}>
      <div data-testid="forensics-validation" data-state={v.state} className="flex flex-col gap-3">
        {v.state === 'not_enough' ? (
          <>
            <Notice state="empty">{v.headline}</Notice>
            <ul className="list-disc pl-5 text-muted">
              {v.reasons.map((r) => (
                <li key={r}>{r}</li>
              ))}
            </ul>
          </>
        ) : v.state === 'failed' ? (
          <Notice state="error">{v.headline}</Notice>
        ) : (
          <>
            <p>{v.headline}</p>
            <ul className="list-disc pl-5 text-xs text-muted">
              {v.notes.map((n) => (
                <li key={n}>{n}</li>
              ))}
              {v.labelFrequency && <li>{v.labelFrequency}</li>}
            </ul>
            <div className="scroll-x overflow-x-auto">
              <table className="w-full min-w-[40rem] text-sm" data-testid="validation-cells">
                <thead className="text-left text-xs text-muted">
                  <tr>
                    <th className="py-1 pr-3 font-normal">Link</th>
                    <th className="py-1 pr-3 font-normal">Strength</th>
                    <th className="py-1 pr-3 font-normal">Pairs flagged</th>
                    <th className="py-1 pr-3 font-normal">Right at least</th>
                    <th className="py-1 pr-3 font-normal">Paper-trail pairs found</th>
                    <th className="py-1 font-normal">90% bar</th>
                  </tr>
                </thead>
                <tbody>
                  {cells.map((c) => (
                    <tr key={`${c.type}/${c.strength}`} data-cell={`${c.type}/${c.strength}`} className="border-t border-line/60 align-top">
                      <td className="py-1 pr-3">{typeLabel(c.type)}</td>
                      <td className="py-1 pr-3">{c.strength}</td>
                      <td className="py-1 pr-3">{c.flagged.toLocaleString('en-US')}</td>
                      <td className="py-1 pr-3">{c.enough ? pctWords(c.precision) : 'too few to measure'}</td>
                      <td className="py-1 pr-3">{pctWords(c.recall)}</td>
                      <td className="py-1">{c.passed ? <Tag strong>above</Tag> : <span className="text-muted">below</span>}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            <p className="text-xs text-muted">“Right at least” is the lower end of the 95% interval of the precision at the rate such pairs occur among all pairs of wallets. A behavioural link shows publicly only when its type is above the 90% bar, two independent kinds of evidence back the pair, and the owner has turned public behavioural links on.</p>
            <ul className="flex flex-col gap-1" data-testid="validation-families">
              {v.independence.map((x) => (
                <li key={x.families} data-verdict={x.verdict}>
                  {x.families.replace('+', ' and ')}: {verdictWords(x.verdict)}
                </li>
              ))}
            </ul>
            {v.model.name ? (
              <p className="text-xs text-muted">
                The pairwise model ({v.model.name}) {v.model.passed ? 'passed' : 'did not pass'} its check
                {v.model.auc != null ? ` (AUC ${v.model.auc.toFixed(3)}, lower end ${v.model.aucLow?.toFixed(3) ?? '–'})` : ''}; it only ever orders links, never shows as evidence.
              </p>
            ) : (
              <p className="text-xs text-muted">No pairwise model is installed: links are ordered by strength alone.</p>
            )}
            {wrongCount(v) > 0 && (
              <details>
                <summary className="cursor-pointer text-muted">What it got wrong ({plural(wrongCount(v), 'example')}, without wallets)</summary>
                <ul className="mt-2 list-disc pl-5 text-xs text-muted" data-testid="validation-failures">
                  {v.failures.map((f, i) => {
                    const [type, strength] = f.cell.split('/')
                    return (
                      <li key={`f${i}`}>
                        {typeLabel(type)} ({strength}): flagged with no paper trail ({plural(f.coins, 'coin')} both entered{f.support != null ? `, ${f.support} together` : ''})
                      </li>
                    )
                  })}
                  {v.missed.map((f, i) => (
                    <li key={`m${i}`}>
                      missed: a pair joined by a {f.route.replace('_', '-')} paper trail that behaviour didn’t find ({plural(f.coins, 'coin')} both entered)
                    </li>
                  ))}
                </ul>
              </details>
            )}
          </>
        )}
        <div className="flex flex-wrap gap-3 text-xs">
          <a href={v.links.markdown} target="_blank" rel="noreferrer">
            The full report (Markdown)
          </a>
          <a href={v.links.json} target="_blank" rel="noreferrer">
            (JSON)
          </a>
        </div>
      </div>
    </Section>
  )
}
