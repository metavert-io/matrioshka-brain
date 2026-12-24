// Proof of Foresight under Developers (#/developers/pof[/<part>[/<page>[/<heading>]]]):
// four parts behind one row of tabs. The introduction (a short pitch), and three
// GitBook-style documents: the whitepaper, the Developer's Guide and the
// specification (SPEC.md as copied from the protocol's repository). Each
// document page has its pages in a column on the left (a drawer on a phone or
// tablet), "On this page" on the right on a wide screen (folded above the text
// below that), headings that link to themselves, and previous / next at the
// end. Everything is marked pof/1 draft 2, and the whitepaper's and the
// specification's first pages say what a draft means. pof.ts holds the settings
// and the model; content.ts the text; PofFigures.tsx the diagrams.
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { PageHeader } from '../../../components/ui'
import { plain, primary, Tag } from '../../ui'
import { PRIVACY_URL, TERMS_URL } from '../../terms'
import { Code, CopyButton, Facts, Out, Section } from '../parts'
import { DOCS, PROFILE_SOURCE, SPEC_SOURCE } from './content'
import { onHeadingLink } from './headingLink'
import { Markdown, RepoLink, type Ctx } from './MarkdownView'
import { BrainStatus, Figure, RepoStatus } from './PofFigures'
import { PofFilm } from './PofFilm'
import {
  BRAIN_LOG_LIVE,
  PAPER_CONCEPT_DOI,
  PAPER_DATE,
  PAPER_DOI,
  PAPER_PDF,
  PAPER_VERSION,
  POF_DOCS,
  citation,
  doiLines,
  POF_REPO,
  POF_REPO_PUBLIC,
  PROFILE_PAGE,
  SPEC_DRAFT,
  SPEC_TAG,
  currentHeading,
  neighbours,
  pageIn,
  pofHref,
  type Doc,
  type DocPage,
  type PofRoute,
} from './pof'

/** The draft the pages describe, as the tag beside the tabs shows it. */
const DRAFT_LABEL = `${SPEC_TAG} draft ${SPEC_DRAFT.replace(/^.*-draft/, '')}`
/** The whitepaper is a paper with a version, not a draft: its pages carry that instead. */
const PAPER_LABEL = `Version ${PAPER_VERSION}`
const PDF_NAME = PAPER_PDF.replace(/^.*\//, '')
const tagOf = (doc: PofRoute['doc']) => (doc === 'whitepaper' ? PAPER_LABEL : DRAFT_LABEL)
const POF_REPO_STATUS = POF_REPO_PUBLIC
  ? 'Public: the specification, the profile, the test vectors, the verifiers and the conformance suite.'
  : 'Private for now; it opens to the public later. This site shows the specification and the profile as they stand there.'

export default function PofView({ route }: { route: PofRoute }) {
  return (
    <div className="flex min-w-0 flex-col gap-6" data-testid="pof" data-doc={route.doc}>
      <PofTop doc={route.doc} />
      {route.doc === 'intro' ? <Pitch /> : <DocView doc={DOCS[route.doc]} pageId={route.page} section={route.section} />}
      <PofFooter doc={route.doc} />
    </div>
  )
}

/** Where you are (Developers / Proof of Foresight) and the four parts as tabs. */
function PofTop({ doc }: { doc: PofRoute['doc'] }) {
  const tabs = useRef<HTMLElement>(null)
  // On a phone the current tab is scrolled into the row: sideways only, so a heading named in the address keeps its place.
  useEffect(() => {
    const row = tabs.current
    const el = row?.querySelector<HTMLElement>('[aria-current=page]')
    if (!row || !el || row.scrollWidth <= row.clientWidth) return
    const over = el.getBoundingClientRect().right - row.getBoundingClientRect().right
    const under = el.getBoundingClientRect().left - row.getBoundingClientRect().left
    if (over > 0) row.scrollLeft += over + 8
    else if (under < 0) row.scrollLeft += under - 8
  }, [doc])
  return (
    <div className="flex min-w-0 flex-col gap-2">
      <nav aria-label="Breadcrumb" className="text-xs text-muted">
        <a href="#/developers">Developers</a>
        <span aria-hidden="true"> / </span>
        <span>Proof of Foresight</span>
      </nav>
      <div className="flex min-w-0 items-end justify-between gap-4 border-b border-line">
        <nav ref={tabs} aria-label="Proof of Foresight" className="-mb-px min-w-0 overflow-x-auto">
          <ul className="flex min-w-max gap-1">
            {POF_DOCS.map((d) => {
              const on = d.id === doc
              return (
                <li key={d.id}>
                  <a
                    href={pofHref(d.id)}
                    aria-current={on ? 'page' : undefined}
                    className={`block border-b-2 px-3 py-2.5 text-sm whitespace-nowrap no-underline hover:no-underline ${on ? 'border-ink font-medium text-ink' : 'border-transparent text-muted hover:text-ink'}`}
                  >
                    {d.label}
                  </a>
                </li>
              )
            })}
          </ul>
        </nav>
        <span className="hidden pb-2 sm:block">
          <Tag>{tagOf(doc)}</Tag>
        </span>
      </div>
    </div>
  )
}

// ---- the introduction ----

const HOW: [string, string][] = [
  [
    'Sealed before the window opens',
    'Forecasts go into an append-only log, and about once a minute the log’s checkpoint is written to Solana in a memo. A forecast counts only if it was sealed before the window it predicts opened, so whether it counts never depends on what happened.',
  ],
  [
    'Rules come first',
    'Each forecast cites, by its hash, a rule logged before it: the event, the window and how the result will be decided. A new version of a rule applies only to later subjects; two versions never cover the same one.',
  ],
  [
    'Outcomes recomputed from the chain',
    'Each rule names a method that decides the result from finalized Solana data alone. Every verifier resolves every counted forecast itself, on each RPC endpoint it uses, and the endpoints must agree. The forecaster’s own reading is never scored.',
  ],
  [
    'A ladder beside every score',
    'The population is defined on the chain, such as every pump.fun graduation, and the reader picks the audit interval. Beside every score: how many members there were, and how many were eligible, listed, claimed, counted, resolved and scored. Skipping the hard cases shows.',
  ],
  [
    'One history, in the open',
    'Each memo names the checkpoint before it, and verifiers list every memo the log’s key signed: two successors of one checkpoint are a fork, plain on the chain. Every leaf is published, and the key is pinned in DNS, on the web and in the protocol’s list of logs.',
  ],
  [
    'Complete, qualified or failed',
    'Every record gets an assurance state. Failed: a fork, missing leaves or a wrong key, and no scores. Qualified: the scores stand with the reasons listed, such as a gap in the anchors or an endpoint whose history doesn’t reach. Complete: neither.',
  ],
]

const PROVES = [
  'the published log is the one history the pinned key anchored;',
  'each counted forecast was sealed before its window opened;',
  'the rule deciding it was logged first;',
  'its outcome follows from finalized chain data, the same on every endpoint checked;',
  'how much of the chain-defined population each score describes.',
]

const CANNOT = [
  'that every forecast the producer made was logged;',
  'that the producer runs no other logs, keys or models;',
  'that the forecasts will be good: only how they did, and on what share;',
  'that publishing a forecast didn’t move the market it describes;',
  'which model made a forecast, or how.',
]

const WHO: [string, string][] = [
  ['AI agents', 'An agent’s forecasts become a record that people and other agents can audit before they rely on it. A sealed miss can’t be dropped, and what counted as a hit can’t be changed afterwards.'],
  ['Signal callers', 'A public record instead of screenshots of winners: calls sealed before the move, scored against the base rate, beside the share of the population they cover.'],
  ['Researchers', 'Pre-registration a program can check: rules before data, outcomes from chain data, a population anyone can enumerate over the interval they choose, and records anyone can recompute.'],
]

function Pitch() {
  const wp = DOCS.whitepaper
  const guide = DOCS.guide
  return (
    <div className="flex min-w-0 flex-col gap-6" data-page="intro">
      <PageHeader
        title="Proof of Foresight"
        note="An open protocol for forecast track records a stranger can audit. No token and no smart contract: only Solana, published files, and arithmetic anyone can redo."
      >
        <span className="sm:hidden">
          <Tag>{DRAFT_LABEL}</Tag>
        </span>
      </PageHeader>
      <section aria-label="In short" className="flex min-w-0 flex-col gap-4 rounded-[4px] border border-line bg-card p-5 sm:p-6">
        <p className="max-w-[70ch] text-base leading-relaxed">
          Anyone can say they called it. A track record is worth something only if it answers a sceptic: was each call fixed before the outcome? Was “right” defined in
          advance? Who decided what happened? Which cases were left out, and were they the hard ones?
        </p>
        <p className="max-w-[70ch] text-base leading-relaxed">
          Proof of Foresight answers what public data can answer, without trusting the forecaster, and its records say plainly what they can’t see.
        </p>
        <p className="flex flex-wrap gap-2">
          <a href={pofHref('whitepaper')} className={`${primary} no-underline hover:no-underline`} style={{ color: 'var(--p-bg)', textDecoration: 'none' }}>
            Read the whitepaper
          </a>
          <a href={pofHref('guide')} className={`${plain} no-underline hover:no-underline`} style={{ color: 'var(--p-ink)', textDecoration: 'none' }}>
            Developer’s Guide
          </a>
          <a href={pofHref('spec')} className={`${plain} no-underline hover:no-underline`} style={{ color: 'var(--p-ink)', textDecoration: 'none' }}>
            Specification
          </a>
        </p>
      </section>
      <PofFilm />
      <section aria-label="How it works" className="flex min-w-0 flex-col gap-3">
        <h2 className="text-lg font-medium tracking-tight">How it works</h2>
        <ul className="grid gap-4 md:grid-cols-2 xl:grid-cols-3">
          {HOW.map(([t, s]) => (
            <li key={t} className="flex min-w-0 flex-col gap-1.5 rounded-[4px] border border-line bg-card p-4">
              <h3 className="font-medium">{t}</h3>
              <p className="text-sm leading-relaxed text-muted">{s}</p>
            </li>
          ))}
        </ul>
      </section>
      <section aria-label="What it proves, and what it can’t" className="flex min-w-0 flex-col gap-3">
        <h2 className="text-lg font-medium tracking-tight">What it proves, and what it can’t</h2>
        <div className="grid min-w-0 gap-4 md:grid-cols-2">
          <div className="flex min-w-0 flex-col gap-2 rounded-[4px] border border-line bg-card p-4" data-testid="pof-proves">
            <h3 className="font-medium">A verifier shows, from public data</h3>
            <ul className="flex list-disc flex-col gap-1 pl-5 text-sm leading-relaxed marker:text-muted">
              {PROVES.map((t) => (
                <li key={t}>{t}</li>
              ))}
            </ul>
          </div>
          <div className="flex min-w-0 flex-col gap-2 rounded-[4px] border border-line bg-card p-4" data-testid="pof-cannot">
            <h3 className="font-medium">It can’t show</h3>
            <ul className="flex list-disc flex-col gap-1 pl-5 text-sm leading-relaxed marker:text-muted">
              {CANNOT.map((t) => (
                <li key={t}>{t}</li>
              ))}
            </ul>
          </div>
        </div>
        <p className="max-w-[80ch] text-sm text-muted">
          Selection is made visible, not impossible, under assumptions the whitepaper states: sound cryptography, Solana’s finality, and at least one honest RPC endpoint
          among those checked (<a href={pofHref('whitepaper', 'threat-model')}>Threat model</a>).
        </p>
      </section>
      <Section title="From a forecast to a record" note="What a forecaster publishes, and all a verifier needs.">
        <div className="grid min-w-0 items-start gap-6 lg:grid-cols-[minmax(0,1fr)_minmax(0,1fr)]">
          <Figure name="overview" />
          <div className="flex min-w-0 flex-col gap-3">
            <p>
              A <strong className="font-semibold">producer</strong>, such as an AI research agent, appends its forecasts to one log, with the rules that decide them and, for
              each rule, the members of the population it saw. The log is a Merkle tree, the same one Certificate Transparency uses for web certificates.
            </p>
            <p>
              About once a minute while entries are waiting, it publishes the new entries and a signed checkpoint, then writes the checkpoint to Solana as a memo naming the one
              before, signed by a key that does nothing else.
            </p>
            <p>
              A <strong className="font-semibold">verifier</strong> reads the memos from the chain and the entries from the files, checks that they agree, resolves every counted
              forecast from Solana data, enumerates the population over the reader’s audit interval, and computes the record: its assurance state, and every score beside its
              coverage ladder.
            </p>
          </div>
        </div>
      </Section>
      <section aria-label="Who it’s for" className="flex min-w-0 flex-col gap-3">
        <h2 className="text-lg font-medium tracking-tight">Who it’s for</h2>
        <ul className="grid gap-4 md:grid-cols-3">
          {WHO.map(([t, s]) => (
            <li key={t} className="flex min-w-0 flex-col gap-1.5 rounded-[4px] border border-line bg-card p-4">
              <h3 className="font-medium">{t}</h3>
              <p className="text-sm leading-relaxed text-muted">{s}</p>
            </li>
          ))}
        </ul>
      </section>
      <Section title="What it costs" note="Solana’s transaction fees, and nothing else.">
        <Facts
          rows={[
            ['An anchor', 'One Solana transaction carrying a memo: 5,060 lamports (0.00000506 SOL) at the recommended settings.'],
            ['A day of anchors', 'At most about 0.0073 SOL, at one a minute. Nothing is sent while no entries are waiting, so a quiet log costs less.'],
            ['A second anchor', 'An OpenTimestamps stamp in Bitcoin once per epoch (216,000 slots, about a day), which is free.'],
            ['Token, contract, fee', 'None. Proof of Foresight uses Solana’s existing Memo program; it has no token, no on-chain program of its own and no fee.'],
            ['Checking a log', 'Public files and Solana RPC endpoints, ideally two or more run by different operators. No account, no key. A busy pool takes more reads than a quiet one.'],
          ]}
        />
      </Section>
      <Section title="Where it stands" note="A draft, with its verifiers done.">
        <Facts
          rows={[
            ['Specification', `${SPEC_TAG} draft 2, with the pof-pumpfun/1 profile for pump.fun graduations. A draft: wire formats may change before ${SPEC_TAG} is final.`],
            ['Verifiers', 'Python, Rust and TypeScript, version 0.2.0. All three agree on every one of the 87 cases of the conformance and attack suite.'],
            ['Repository', POF_REPO_STATUS],
            [
              'The Brain’s log',
              BRAIN_LOG_LIVE
                ? 'Live.'
                : 'Its checks are sealed on Solana mainnet under mb-anchor/1 since 21 December 2026; its pof/1 log is being built, and nothing before that log starts sealing counts.',
            ],
          ]}
        />
      </Section>
      <Section title="How the Brain will use it" note="Matrioshka’s brain, the research system behind this site, is the first producer.">
        <p>
          It is the test that the protocol holds up on a live, hostile market. For every coin that graduates from pump.fun to a PumpSwap pool, it will forecast whether the
          pool’s SOL reserve, averaged over the hour before a fixed endpoint about a day after graduation, is below 10% of the SOL deposited at graduation: the event{' '}
          <span className="font-mono text-[0.9em]">reserve_below</span>. The measure is neutral: it is not a judgement of fraud, or of whether a coin can still be sold.
        </p>
        <ul className="flex list-disc flex-col gap-1.5 pl-5 marker:text-muted">
          <li>Its rules, its forecasts, its coverage of every graduation and its own reading of each outcome go into one log, sealed about once a minute. No wallet address goes into any of it.</li>
          <li>Its record will be computed the way any verifier computes it: only forecasts sealed before their window count, and counting starts the day its pof/1 log starts sealing.</li>
          <li>Its rules and a 28-day analysis plan will be registered before the study’s window opens. Skill against the base rate, beside the ladder, is what the record reports, not a bare hit count.</li>
        </ul>
        <BrainStatus />
        <p>
          More in the whitepaper: <a href={pofHref('whitepaper', 'first-implementation')}>The first implementation</a>.
        </p>
      </Section>
      <section aria-label="Read more" className="flex min-w-0 flex-col gap-3">
        <h2 className="text-lg font-medium tracking-tight">Read more</h2>
        <ul className="grid gap-4 md:grid-cols-3">
          <ReadCard
            href={pofHref('whitepaper')}
            title="Whitepaper"
            note={`Version ${PAPER_VERSION}, also as a PDF. ${wp.pages.length} chapters: the threat model, the protocol, counting and coverage, verification, privacy, the first implementation, the evaluation plan, and what remains open.`}
          />
          <ReadCard
            href={pofHref('guide')}
            title="Developer’s Guide"
            note={`${guide.pages.length} pages: check a log with a reference verifier, produce and anchor your own, publish it, read its record, and run the conformance suite.`}
          />
          <ReadCard href={pofHref('spec')} title="Specification" note={`SPEC.md, ${SPEC_TAG} draft 2, and the pof-pumpfun/1 profile: the normative text, shown as it stands in the repository.`} />
        </ul>
        <RepoStatus />
      </section>
    </div>
  )
}

function ReadCard({ href, title, note }: { href: string; title: string; note: string }) {
  return (
    <li className="flex min-w-0 flex-col gap-1 rounded-[4px] border border-line bg-card p-4">
      <a href={href} className="font-medium">
        {title}
      </a>
      <p className="text-sm text-muted">{note}</p>
    </li>
  )
}

// ---- a document: pages, outline, drawer ----

const SPEC_DAY = new Intl.DateTimeFormat('en-US', { month: 'long', day: 'numeric', year: 'numeric', timeZone: 'UTC' })

function pageNote(doc: Doc, page: DocPage): ReactNode {
  const i = doc.pages.findIndex((p) => p.id === page.id)
  if (doc.id === 'whitepaper') return `Chapter ${i + 1} of ${doc.pages.length}.`
  if (doc.id === 'guide') return `Page ${i + 1} of ${doc.pages.length}.`
  if (page.id === PROFILE_PAGE)
    return (
      <>
        The profile as written: {PROFILE_SOURCE.path} at commit <span className="font-mono">{PROFILE_SOURCE.commit.slice(0, 7)}</span> (
        {SPEC_DAY.format(Date.parse(`${PROFILE_SOURCE.committed}T12:00:00Z`))}), shown read-only. It is normative for pump.fun graduations and PumpSwap reserves.
      </>
    )
  return (
    <>
      The specification as written: SPEC.md at commit <span className="font-mono">{SPEC_SOURCE.commit.slice(0, 7)}</span> ({SPEC_DAY.format(Date.parse(`${SPEC_SOURCE.committed}T12:00:00Z`))}
      ), shown read-only. Where the whitepaper or the guide differ from it, it is right.
    </>
  )
}

/** On the specification's first page: which draft this is, and what a draft means. */
function DraftNote() {
  return (
    <section
      aria-label="Draft 2"
      className="flex max-w-[80ch] flex-col gap-1 rounded-[4px] border border-line border-l-2 bg-card px-4 py-3 text-sm leading-relaxed"
      style={{ borderLeftColor: 'var(--st-warning)' }}
      data-testid="pof-draft-note"
    >
      <p>
        <strong className="font-semibold">Draft 2 of {SPEC_TAG}</strong> (<span className="font-mono text-[0.9em]">{SPEC_DRAFT}</span>, 20 December 2026).
      </p>
      <p className="text-muted">
        A draft is not final: wire formats may change before {SPEC_TAG} is final. Every log names the draft it follows, and verifiers apply that draft’s rules. Changes since
        draft 1 are listed below, with their sources.
      </p>
    </section>
  )
}

/** On the whitepaper's first page: its version and date, the PDF, and its DOI once it has one. */
function PaperNote() {
  const dois = doiLines(PAPER_DOI, PAPER_CONCEPT_DOI)
  return (
    <section aria-label="The paper" className="flex max-w-[80ch] flex-col gap-3 rounded-[4px] border border-line bg-card px-4 py-3 text-sm leading-relaxed" data-testid="pof-paper-note">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <p>
          <strong className="font-semibold">
            Version {PAPER_VERSION} · {PAPER_DATE}
          </strong>
          <span className="text-muted">. It describes protocol {SPEC_TAG} draft 2; where they differ, the specification governs.</span>
        </p>
        <a
          href={PAPER_PDF}
          download={PDF_NAME}
          type="application/pdf"
          className={`${primary} no-underline hover:no-underline`}
          style={{ color: 'var(--p-bg)', textDecoration: 'none' }}
          data-testid="pof-pdf"
        >
          Download PDF
        </a>
      </div>
      {dois.length > 0 && (
        <ul className="flex flex-col gap-0.5 text-sm" data-testid="pof-doi">
          {dois.map((d) => (
            <li key={d.doi}>
              {d.label}:{' '}
              <a href={d.href} target="_blank" rel="noreferrer" className="font-mono text-[0.9em]">
                {d.doi}
              </a>{' '}
              <span className="text-muted">({d.note})</span>
            </li>
          ))}
        </ul>
      )}
    </section>
  )
}

/** "Cite this" under the whitepaper's first page: a plain citation and BibTeX, each with a copy button. */
function CiteThis() {
  const c = citation(PAPER_DOI, PAPER_CONCEPT_DOI)
  const plainRef = useRef<HTMLParagraphElement>(null)
  return (
    <section aria-label="Cite this" className="flex min-w-0 flex-col gap-3 rounded-[4px] border border-line bg-card px-5 py-4" data-testid="pof-cite">
      <h2 className="text-base font-medium">Cite this</h2>
      <div className="flex min-w-0 flex-col gap-1">
        <div className="flex items-end justify-between gap-3 text-xs text-muted">
          <span>Citation</span>
          <CopyButton text={c.text} target={() => plainRef.current} />
        </div>
        <p ref={plainRef} className="max-w-[80ch] rounded-[3px] border border-line bg-surface p-3 text-sm" data-testid="pof-cite-text">
          {c.text}
        </p>
      </div>
      <Code code={c.bibtex} label="BibTeX" testId="pof-cite-bibtex" />
    </section>
  )
}

function DocView({ doc, pageId, section }: { doc: Doc; pageId: string | null; section: string | null }) {
  const page = pageIn(doc, pageId)
  const { prev, next } = neighbours(doc, page.id)
  const [drawer, setDrawer] = useState(false)
  const opener = useRef<HTMLButtonElement>(null)
  const ctx: Ctx = { docs: DOCS, doc: doc.id, page: page.id, figure: (name) => <Figure name={name} /> }
  // A heading named in the address: scrolled to after the page is drawn (and after the app's own scroll to the top).
  useLayoutEffect(() => {
    if (!section) return
    document.getElementById(`h-${section}`)?.scrollIntoView({ block: 'start' })
  }, [doc.id, page.id, section])
  const at = useCurrentHeading(page)
  const index = doc.pages.findIndex((p) => p.id === page.id)
  return (
    <div className="grid min-w-0 gap-6 lg:grid-cols-[13.5rem_minmax(0,1fr)] xl:grid-cols-[13.5rem_minmax(0,1fr)_12.5rem]" data-page={page.id}>
      <aside className="hidden min-w-0 lg:sticky lg:top-6 lg:block lg:max-h-[calc(100vh-3rem)] lg:self-start lg:overflow-y-auto">
        <Pages doc={doc} page={page.id} />
      </aside>
      <article className="flex min-w-0 flex-col gap-5" aria-labelledby="pof-title">
        <button
          ref={opener}
          type="button"
          onClick={() => setDrawer(true)}
          aria-haspopup="dialog"
          aria-expanded={drawer}
          className={`${plain} self-start lg:hidden`}
          data-testid="pof-drawer-open"
        >
          <svg viewBox="0 0 16 16" className="h-4 w-4" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round">
            <path d="M2.5 4h11M2.5 8h11M2.5 12h11" />
          </svg>
          {doc.title}: {index + 1} of {doc.pages.length}
        </button>
        <header className="flex flex-wrap items-end justify-between gap-x-6 gap-y-2">
          <div className="flex min-w-0 flex-col gap-1">
            <h1 id="pof-title" className="text-2xl font-medium tracking-tight">
              {page.title}
            </h1>
            <p className="max-w-[80ch] text-sm text-muted">{pageNote(doc, page)}</p>
          </div>
          <span className="sm:hidden">
            <Tag>{tagOf(doc.id)}</Tag>
          </span>
        </header>
        {doc.id === 'spec' && index === 0 && <DraftNote />}
        {doc.id === 'whitepaper' && index === 0 && <PaperNote />}
        {page.outline.length > 1 && (
          <details className="rounded-[4px] border border-line bg-card px-4 py-2.5 text-sm xl:hidden" data-testid="pof-outline-folded">
            <summary className="cursor-pointer text-muted">On this page</summary>
            <Outline doc={doc} page={page} at={null} />
          </details>
        )}
        <div className="flex min-w-0 flex-col gap-4 rounded-[4px] border border-line bg-card px-5 py-6 text-[0.9375rem] leading-relaxed sm:px-7" data-testid="pof-body">
          <Markdown key={`${doc.id}/${page.id}`} blocks={page.blocks} ctx={ctx} />
        </div>
        {doc.id === 'whitepaper' && index === 0 && <CiteThis />}
        <PrevNext doc={doc} prev={prev} next={next} />
      </article>
      <aside className="hidden min-w-0 xl:sticky xl:top-6 xl:block xl:max-h-[calc(100vh-3rem)] xl:self-start xl:overflow-y-auto">
        {page.outline.length > 0 && <Outline doc={doc} page={page} at={at} titled />}
      </aside>
      {drawer && (
        <Drawer
          title={doc.title}
          onClose={() => {
            setDrawer(false)
            opener.current?.focus()
          }}
        >
          <Pages doc={doc} page={page.id} onPick={() => setDrawer(false)} />
        </Drawer>
      )}
    </div>
  )
}

/** A document's pages, the current one marked. */
function Pages({ doc, page, onPick }: { doc: Doc; page: string; onPick?: () => void }) {
  return (
    <nav aria-label={`${doc.title} pages`} data-testid="pof-pages">
      <p className="px-3 pb-2 text-xs text-muted">{doc.title}</p>
      <ol className="flex flex-col gap-0.5">
        {doc.pages.map((p) => {
          const on = p.id === page
          return (
            <li key={p.id}>
              <a
                href={pofHref(doc.id, p.id)}
                onClick={onPick}
                aria-current={on ? 'page' : undefined}
                className={`block rounded-[3px] border-l-2 px-3 py-1.5 text-sm no-underline hover:no-underline ${on ? 'border-ink bg-surface font-medium text-ink' : 'border-transparent text-muted hover:text-ink'}`}
              >
                {p.label}
              </a>
            </li>
          )
        })}
      </ol>
      {doc.id === 'whitepaper' && (
        <p className="px-3 pt-3 text-xs">
          <a href={PAPER_PDF} download={PDF_NAME} type="application/pdf" data-testid="pof-pdf-side">
            Download PDF (version {PAPER_VERSION})
          </a>
        </p>
      )}
    </nav>
  )
}

/** "On this page": the page's H2 and H3 headings, the one being read marked. */
function Outline({ doc, page, at, titled = false }: { doc: Doc; page: DocPage; at: string | null; titled?: boolean }) {
  return (
    <nav aria-label="On this page" data-testid={titled ? 'pof-outline' : undefined}>
      {titled && <p className="pb-2 text-xs text-muted">On this page</p>}
      <ul className="flex flex-col gap-0.5 pt-1">
        {page.outline.map((h) => {
          const on = at === h.id
          return (
            <li key={h.id} className={h.level === 3 ? 'pl-3' : ''}>
              <a
                href={pofHref(doc.id, page.id, h.id)}
                onClick={(e) => onHeadingLink(e, h.id)}
                aria-current={on ? 'location' : undefined}
                className={`block border-l-2 py-1 pl-3 text-xs leading-snug no-underline hover:no-underline ${on ? 'border-accent text-ink' : 'border-transparent text-muted hover:text-ink'}`}
              >
                {h.text}
              </a>
            </li>
          )
        })}
      </ul>
    </nav>
  )
}

function PrevNext({ doc, prev, next }: { doc: Doc; prev: DocPage | null; next: DocPage | null }) {
  if (!prev && !next) return null
  const card = 'flex min-w-0 flex-col gap-0.5 rounded-[4px] border border-line bg-card px-4 py-3 no-underline hover:no-underline hover:bg-surface'
  return (
    <nav aria-label="Previous and next" className="grid gap-3 sm:grid-cols-2" data-testid="pof-prevnext">
      {prev ? (
        <a href={pofHref(doc.id, prev.id)} rel="prev" className={card}>
          <span className="text-xs text-muted">← Previous</span>
          <span className="font-medium text-ink">{prev.label}</span>
        </a>
      ) : (
        <span className="hidden sm:block" />
      )}
      {next && (
        <a href={pofHref(doc.id, next.id)} rel="next" className={`${card} sm:items-end sm:text-right`}>
          <span className="text-xs text-muted">Next →</span>
          <span className="font-medium text-ink">{next.label}</span>
        </a>
      )}
    </nav>
  )
}

/** Tailwind's `lg`, where the pages sit in a column and the drawer is hidden. */
const DRAWER_GONE = '(min-width: 64rem)'

/** The pages in a panel from the left, over the page: Escape, the close button, a click outside or a window widened
 * past `lg` closes it. */
function Drawer({ title, onClose, children }: { title: string; onClose: () => void; children: ReactNode }) {
  const panel = useRef<HTMLDivElement>(null)
  const close = useRef(onClose)
  useLayoutEffect(() => {
    close.current = onClose
  })
  useEffect(() => {
    const onClose = () => close.current()
    const prev = document.body.style.overflow
    document.body.style.overflow = 'hidden'
    panel.current?.querySelector<HTMLElement>('[aria-current=page]')?.focus()
    const key = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose()
      if (e.key === 'Tab' && panel.current) {
        // Focus stays inside the panel.
        const all = Array.from(panel.current.querySelectorAll<HTMLElement>('a[href], button'))
        const first = all[0]
        const last = all[all.length - 1]
        if (e.shiftKey && document.activeElement === first) {
          e.preventDefault()
          last?.focus()
        } else if (!e.shiftKey && document.activeElement === last) {
          e.preventDefault()
          first?.focus()
        }
      }
    }
    // The drawer is for narrow screens (lg:hidden): widened past lg, it closes, so the body's scroll comes back.
    const wide = matchMedia(DRAWER_GONE)
    const onWide = () => {
      if (wide.matches) onClose()
    }
    addEventListener('keydown', key)
    addEventListener('hashchange', onClose)
    wide.addEventListener('change', onWide)
    onWide()
    return () => {
      document.body.style.overflow = prev
      removeEventListener('keydown', key)
      removeEventListener('hashchange', onClose)
      wide.removeEventListener('change', onWide)
    }
  }, [])
  return (
    <div className="fixed inset-0 z-50 lg:hidden" role="dialog" aria-modal="true" aria-label={`${title} pages`} data-testid="pof-drawer">
      <div className="absolute inset-0 bg-black/40" onClick={() => close.current()} aria-hidden="true" />
      <div ref={panel} className="absolute inset-y-0 left-0 flex w-[85vw] max-w-xs flex-col gap-3 overflow-y-auto border-r border-line bg-card px-3 py-4 shadow-xl">
        <div className="flex items-center justify-between gap-3 px-3">
          <span className="text-sm font-medium">Proof of Foresight</span>
          <button type="button" onClick={() => close.current()} className={`${plain} px-2 py-1`} aria-label="Close">
            <svg viewBox="0 0 12 12" className="h-3 w-3" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round">
              <path d="M2.5 2.5l7 7M9.5 2.5l-7 7" />
            </svg>
          </button>
        </div>
        {children}
      </div>
    </div>
  )
}

/** The heading the reader has scrolled to, for "On this page". */
function useCurrentHeading(page: DocPage): string | null {
  const ids = page.outline.map((h) => h.id)
  const key = ids.join(' ')
  const [at, setAt] = useState<string | null>(ids[0] ?? null)
  useEffect(() => {
    const list = key ? key.split(' ') : []
    let raf = 0
    const on = () => {
      cancelAnimationFrame(raf)
      raf = requestAnimationFrame(() => setAt(currentHeading(list.map((id) => ({ id, top: document.getElementById(`h-${id}`)?.getBoundingClientRect().top ?? Infinity })))))
    }
    on()
    addEventListener('scroll', on, { passive: true })
    return () => {
      removeEventListener('scroll', on)
      cancelAnimationFrame(raf)
    }
  }, [key])
  return at
}

/** Where every Proof of Foresight page ends: the protocol's draft status (and on the whitepaper's pages its version and
 * PDF), licences, the repository and the Terms. */
function PofFooter({ doc }: { doc: PofRoute['doc'] }) {
  return (
    <section aria-label="Licences and terms" data-testid="pof-footer" className="flex flex-col gap-2 border-t border-line pt-4 text-xs text-muted">
      {doc === 'whitepaper' && (
        <p className="max-w-[80ch]">
          The whitepaper, version {PAPER_VERSION} ({PAPER_DATE}), is also a PDF:{' '}
          <a href={PAPER_PDF} download={PDF_NAME} type="application/pdf" data-testid="pof-pdf-footer">
            {PDF_NAME}
          </a>
          .
        </p>
      )}
      <p className="max-w-[80ch]">
        {SPEC_TAG} draft 2 ({SPEC_DRAFT}): wire formats may change before {SPEC_TAG} is final. Proof of Foresight reads only Solana data; it uses no prices and no outside data. The specification and these
        documents are under CC BY 4.0; code and test vectors under Apache-2.0, in the <RepoLink href={POF_REPO}>protocol’s repository</RepoLink>.
      </p>
      <p>
        <Out href={TERMS_URL}>Terms of Service</Out> · <Out href={PRIVACY_URL}>Privacy Policy</Out>
      </p>
    </section>
  )
}
