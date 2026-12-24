// The Proof of Foresight docs' figures, placed in a page's Markdown with
// `::figure <name>` (pof.ts lists the names). The whitepaper's Figures 1 to 7
// are the paper's (draft 2), redrawn for the web: narrow enough to read on a
// phone (a 340-unit view box, at most 400 to 460 px wide on a wide screen), in
// the site's colour tokens, so light and dark both hold. The guide adds the
// Merkle tree with an inclusion proof and one chart (the Brier score of the
// best constant forecast, by the dataviz rules: one series in the chart blue,
// 2 px line, hairline grid, a marked point labelled directly, a crosshair and
// tooltip on hover and on the arrow keys, and a table view). Two callouts
// follow the settings in pof.ts (the Brain's log, the repository).
import { useId, useState, type CSSProperties, type ReactNode } from 'react'
import { BRAIN_LOG_LIVE, BRAIN_LOG_URL, BRAIN_ORIGIN, POF_REPO, POF_REPO_PUBLIC, type FigureName } from './pof'
import { C } from '../parts'

const ink: CSSProperties = { fill: 'var(--c-text)' }
const muted: CSSProperties = { fill: 'var(--c-text-2)' }
const accent: CSSProperties = { fill: 'var(--c-s1)' }
const red: CSSProperties = { fill: 'var(--st-critical)' }
const mono: CSSProperties = { fontFamily: 'var(--font-mono)' }
const bold: CSSProperties = { fontWeight: 600 }
const box: CSSProperties = { fill: 'var(--c-surface)', stroke: 'var(--c-axis)', strokeWidth: 1 }
const hot: CSSProperties = { fill: 'var(--c-s1-wash)', stroke: 'var(--c-s1)', strokeWidth: 2 }
const path: CSSProperties = { fill: 'var(--c-surface)', stroke: 'var(--c-s1)', strokeWidth: 2 }
const chip: CSSProperties = { fill: 'var(--c-surface)', stroke: 'var(--c-s1)', strokeWidth: 1.25 }
const wash: CSSProperties = { fill: 'var(--c-s1-wash)' }
const solid: CSSProperties = { fill: 'var(--c-s1)' }
const bad: CSSProperties = { fill: 'var(--c-surface)', stroke: 'var(--st-critical)', strokeWidth: 1.5, strokeDasharray: '4 3' }
const line: CSSProperties = { stroke: 'var(--c-text-2)', strokeWidth: 1.25, fill: 'none' }
const aline: CSSProperties = { stroke: 'var(--c-s1)', strokeWidth: 1.5, fill: 'none' }
const rline: CSSProperties = { stroke: 'var(--st-critical)', strokeWidth: 1.5, fill: 'none' }
const grid: CSSProperties = { stroke: 'var(--c-grid)', strokeWidth: 1 }
const axis: CSSProperties = { stroke: 'var(--c-text)', strokeWidth: 1.25, fill: 'none' }
const dashed: CSSProperties = { stroke: 'var(--c-text-2)', strokeWidth: 1.25, strokeDasharray: '3 3', fill: 'none' }
/** A ring of the surface round text, so a line it crosses doesn't run through it. */
const halo: CSSProperties = { paintOrder: 'stroke', stroke: 'var(--c-surface)', strokeWidth: 4, strokeLinejoin: 'round' }
/** Text on the chart blue: white in both themes (the blue is mid-dark in light and dark). */
const onSolid: CSSProperties = { fill: '#ffffff' }

type Markers = { arrow: string; redArrow: string; blueArrow: string }

function Frame({
  name,
  title,
  caption,
  viewBox,
  narrow = false,
  children,
}: {
  name: string
  title: string
  caption: ReactNode
  viewBox: string
  /** Tall figures stay a little narrower on a wide screen. */
  narrow?: boolean
  children: (m: Markers) => ReactNode
}) {
  const id = useId().replace(/:/g, '')
  const marker = (suffix: string, fill: string) => (
    <marker id={`${id}-${suffix}`} viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
      <path d="M0 1 L9 5 L0 9 z" style={{ fill }} />
    </marker>
  )
  return (
    <figure className={`mx-auto flex w-full ${narrow ? 'max-w-[400px]' : 'max-w-[460px]'} flex-col gap-2 py-1`} data-figure={name}>
      <svg viewBox={viewBox} role="img" aria-labelledby={`${id}-t`} className="h-auto w-full overflow-visible" style={{ fontFamily: 'var(--font-text)', fontSize: 12 }}>
        <title id={`${id}-t`}>{title}</title>
        <defs>
          {marker('a', 'var(--c-text-2)')}
          {marker('r', 'var(--st-critical)')}
          {marker('b', 'var(--c-s1)')}
        </defs>
        {children({ arrow: `url(#${id}-a)`, redArrow: `url(#${id}-r)`, blueArrow: `url(#${id}-b)` })}
      </svg>
      <figcaption className="text-xs leading-relaxed text-muted">{caption}</figcaption>
    </figure>
  )
}

/** Lines of text, one under another. */
function Lines({ x, y, lines, lh = 13, style, anchor }: { x: number; y: number; lines: ReactNode[]; lh?: number; style?: CSSProperties; anchor?: 'start' | 'middle' | 'end' }) {
  return (
    <text x={x} y={y} style={style} textAnchor={anchor}>
      {lines.map((l, i) => (
        <tspan key={i} x={x} dy={i === 0 ? 0 : lh}>
          {l}
        </tspan>
      ))}
    </text>
  )
}

/** A numbered step in a filled circle. */
function Badge({ x, y, n }: { x: number; y: number; n: string }) {
  return (
    <g>
      <circle cx={x} cy={y} r={7} style={solid} />
      <text x={x} y={y + 3.5} textAnchor="middle" style={{ ...onSolid, fontSize: 9.5, fontWeight: 700 }}>
        {n}
      </text>
    </g>
  )
}

// ---- Figure 1: Proof of Foresight at a glance ----

function Overview() {
  const kinds: [string, string][] = [
    ['log', 'declaration, pledges'],
    ['rule', 'how claims are decided'],
    ['claim', 'a forecast'],
    ['outcome', 'the producer’s resolution'],
    ['coverage', 'per rule: who got claims'],
  ]
  const steps: [string, string][] = [
    ['V1', 'pins, chain, history horizons'],
    ['V2', 'every anchor statement of the key'],
    ['V3', 'one chain of anchors, no fork'],
    ['V4', 'leaves give every anchored root'],
    ['V5–V7', 'entries, seal slots, references'],
    ['V8', 'outcomes, endpoints agreeing'],
    ['V9', 'population; coverage per rule'],
    ['V10', 'OpenTimestamps, pin dates'],
    ['V11', 'the record'],
  ]
  return (
    <Frame
      name="overview"
      narrow
      title="Proof of Foresight at a glance: the producer's log, its published files, signed checkpoints anchored in a Solana memo chain, pins and OpenTimestamps; a verifier reads only public data and outputs a record."
      viewBox="0 0 340 742"
      caption="Proof of Foresight at a glance. The producer appends five kinds of entry to one Merkle log, publishes every leaf and a signed checkpoint (1), and anchors the checkpoint as a Solana memo naming the previous one (2); it stamps checkpoints and pins with OpenTimestamps. A verifier reads only public data, for an audit interval its reader chooses, runs steps V1 to V11, and outputs a record with an assurance state and the coverage ladder beside every score."
    >
      {({ arrow, blueArrow }) => (
        <>
          {/* Producer */}
          <rect x={10} y={6} width={320} height={112} rx={4} style={{ ...box, fill: 'var(--c-s1-wash)', stroke: 'none' }} />
          <text x={22} y={25} style={{ ...ink, ...bold, fontSize: 13 }}>
            Producer
          </text>
          <text x={92} y={25} style={{ ...muted, fontSize: 11 }}>
            makes forecasts, runs the log
          </text>
          {kinds.map(([k, d], i) => (
            <g key={k}>
              <rect x={22} y={36 + i * 16} width={64} height={13} rx={2} style={chip} />
              <text x={54} y={46 + i * 16} textAnchor="middle" style={{ ...accent, ...mono, fontSize: 9.5 }}>
                {k}
              </text>
              <text x={96} y={46.5 + i * 16} style={{ ...ink, fontSize: 11 }}>
                {d}
              </text>
            </g>
          ))}
          <line x1={85} y1={119} x2={85} y2={141} style={line} markerEnd={arrow} />
          <text x={93} y={134} style={{ ...muted, fontSize: 10.5 }}>
            appends each entry
          </text>
          {/* Merkle log */}
          <rect x={10} y={144} width={150} height={104} rx={4} style={box} />
          <text x={22} y={162} style={{ ...ink, ...bold }}>
            Merkle log
          </text>
          <text x={22} y={176} style={{ ...muted, fontSize: 10.5 }}>
            append-only, RFC 6962
          </text>
          {[
            [85, 190, 57, 207],
            [85, 190, 113, 207],
            [57, 207, 43, 222],
            [57, 207, 71, 222],
            [113, 207, 99, 222],
            [113, 207, 127, 222],
          ].map(([a, b, c, d], i) => (
            <line key={i} x1={a} y1={b} x2={c} y2={d} style={{ ...aline, strokeWidth: 1.25 }} />
          ))}
          <circle cx={85} cy={190} r={4} style={solid} />
          <circle cx={57} cy={207} r={3} style={path} />
          <circle cx={113} cy={207} r={3} style={path} />
          {[43, 71, 99, 127].map((x) => (
            <rect key={x} x={x - 6} y={222} width={12} height={10} rx={1} style={chip} />
          ))}
          <text x={85} y={244} textAnchor="middle" style={{ ...muted, fontSize: 10 }}>
            leaf i = entry i, in order
          </text>
          {/* Signed checkpoint */}
          <line x1={161} y1={196} x2={178} y2={196} style={line} markerEnd={arrow} />
          <rect x={180} y={144} width={150} height={104} rx={4} style={path} />
          <text x={190} y={162} style={{ ...ink, ...bold }}>
            Signed checkpoint
          </text>
          <text x={190} y={176} style={{ ...muted, fontSize: 10.5 }}>
            C2SP note, anchor key
          </text>
          <Lines x={190} y={196} lines={['<origin>', '<size>', '<root>']} lh={12} style={{ ...ink, ...mono, fontSize: 10 }} />
          <text x={190} y={238} style={{ ...accent, ...mono, fontSize: 9 }}>
            pof/1 prev &lt;size&gt; &lt;root&gt;
          </text>
          {/* 1 publish, 2 anchor */}
          <line x1={85} y1={249} x2={85} y2={273} style={line} markerEnd={arrow} />
          <Badge x={101} y={261} n="1" />
          <text x={112} y={265} style={{ ...ink, fontSize: 11 }}>
            publish
          </text>
          <line x1={255} y1={249} x2={255} y2={273} style={line} markerEnd={arrow} />
          <Badge x={271} y={261} n="2" />
          <text x={282} y={265} style={{ ...ink, fontSize: 11 }}>
            anchor
          </text>
          {/* Published files */}
          <rect x={10} y={276} width={150} height={90} rx={4} style={box} />
          <text x={22} y={294} style={{ ...ink, ...bold }}>
            Published files
          </text>
          <Lines x={22} y={310} lines={['every leaf, as C2SP tiles', 'a signed checkpoint for', 'every anchored size', 'open to anyone, no account']} style={{ ...ink, fontSize: 10.5 }} />
          {/* Solana memo chain */}
          <rect x={180} y={276} width={150} height={90} rx={4} style={hot} />
          <text x={190} y={294} style={{ ...ink, ...bold }}>
            Solana memo chain
          </text>
          {[0, 1, 2].map((i) => (
            <g key={i}>
              <rect x={189 + i * 50} y={302} width={34} height={17} rx={2} style={chip} />
              <text x={206 + i * 50} y={314} textAnchor="middle" style={{ ...accent, fontSize: 8.5 }}>
                memo {i + 1}
              </text>
              {i > 0 && <line x1={188 + i * 50} y1={310.5} x2={224 + (i - 1) * 50} y2={310.5} style={{ ...aline, strokeWidth: 1 }} markerEnd={blueArrow} />}
            </g>
          ))}
          <Lines x={190} y={336} lines={['each names the previous', 'finalized one, about', 'once a minute']} lh={12} style={{ ...ink, fontSize: 10.5 }} />
          {/* Pins and the second anchor */}
          <rect x={10} y={378} width={150} height={84} rx={4} style={box} />
          <text x={22} y={396} style={{ ...ink, ...bold }}>
            Pins <tspan style={{ ...muted, fontWeight: 400, fontSize: 10.5 }}>(at least 2 of 3)</tspan>
          </text>
          <Lines x={22} y={412} lines={['DNS TXT record', '/.well-known/pof.json', 'the repository’s log list', 'one dated in Bitcoin']} style={{ ...ink, fontSize: 10.5 }} />
          <rect x={180} y={378} width={150} height={84} rx={4} style={box} />
          <text x={190} y={396} style={{ ...ink, ...bold }}>
            Second anchor
          </text>
          <Lines x={190} y={412} lines={['OpenTimestamps in Bitcoin,', 'once per epoch of 216,000', 'slots; also dates a pin']} style={{ ...ink, fontSize: 10.5 }} />
          {/* Into the verifier */}
          <text x={170} y={484} textAnchor="middle" style={{ ...muted, fontSize: 10.5 }}>
            every leaf · the pinned key · anchor statements
          </text>
          <line x1={30} y1={463} x2={30} y2={496} style={line} markerEnd={arrow} />
          <line x1={310} y1={463} x2={310} y2={496} style={line} markerEnd={arrow} />
          {/* Verifier */}
          <rect x={10} y={498} width={320} height={166} rx={4} style={{ ...box, fill: 'var(--c-s1-wash)', stroke: 'none' }} />
          <text x={22} y={517} style={{ ...ink, ...bold, fontSize: 13 }}>
            Verifier
          </text>
          <text x={84} y={517} style={{ ...muted, fontSize: 10.5 }}>
            public data only, over an audit
          </text>
          <text x={84} y={530} style={{ ...muted, fontSize: 10.5 }}>
            interval the reader chooses
          </text>
          {steps.map(([v, t], i) => (
            <g key={v}>
              <text x={22} y={550 + i * 13.5} style={{ ...accent, ...bold, fontSize: 10.5 }}>
                {v}
              </text>
              <text x={66} y={550 + i * 13.5} style={{ ...ink, fontSize: 10.5 }}>
                {t}
              </text>
            </g>
          ))}
          <line x1={170} y1={665} x2={170} y2={683} style={line} markerEnd={arrow} />
          {/* The record */}
          <rect x={10} y={686} width={320} height={52} rx={4} style={solid} />
          <text x={22} y={704} style={{ ...onSolid, ...bold }}>
            pof-record/1
          </text>
          <Lines
            x={22}
            y={719}
            lines={['assurance: complete, qualified or failed; scores,', 'each beside its coverage ladder; violations']}
            lh={12}
            style={{ ...onSolid, fontSize: 10.5 }}
          />
        </>
      )}
    </Frame>
  )
}

// ---- Figure 2: the log, its memo chain and a fork ----

function MemoChain() {
  const rows = [
    { size: 3, prev: 0, root: 'R3', prevRoot: 'R0', seals: 'seals leaves 0–2 · R0 = H("")' },
    { size: 6, prev: 3, root: 'R6', prevRoot: 'R3', seals: 'seals leaves 3–5' },
    { size: 9, prev: 6, root: 'R9', prevRoot: 'R6', seals: 'seals leaves 6–8' },
  ]
  const y0 = (i: number) => 58 + i * 84
  return (
    <Frame
      name="memo-chain"
      title="One log, three checkpoints, one chain of memos, and a fork: a second memo by the same key naming checkpoint 3 with a different root."
      viewBox="0 0 340 410"
      caption="One log, three checkpoints, one chain of memos. Filled leaves are those added since the previous checkpoint; each anchor seals them. Each memo states its checkpoint’s size and root and those of the previous one, back to the empty tree (R0). A second memo by the same key that names checkpoint 3 as its predecessor with a different root is a fork: the verifier finds it because it lists every anchor statement the key signed (V2), and the run fails (V3)."
    >
      {({ arrow, redArrow, blueArrow }) => (
        <>
          <rect x={10} y={4} width={10} height={10} rx={1} style={solid} />
          <text x={26} y={13} style={{ ...muted, fontSize: 10.5 }}>
            a leaf added since the last checkpoint
          </text>
          <text x={10} y={40} style={{ ...ink, ...bold }}>
            Merkle log <tspan style={{ ...muted, fontWeight: 400, fontSize: 10.5 }}>one tree, growing</tspan>
          </text>
          <text x={186} y={40} style={{ ...ink, ...bold }}>
            Solana <tspan style={{ ...muted, fontWeight: 400, fontSize: 10.5 }}>anchor memos</tspan>
          </text>
          {rows.map((r, i) => {
            const y = y0(i)
            return (
              <g key={r.size}>
                {Array.from({ length: r.size }, (_, k) => (
                  <rect key={k} x={10 + k * 15} y={y + 4} width={12} height={12} rx={1} style={k >= r.prev ? solid : chip} />
                ))}
                <text x={10} y={y + 32} style={{ ...ink, fontSize: 10.5 }}>
                  checkpoint: size {r.size}, root {r.root}
                </text>
                <line x1={150} y1={y + 10} x2={184} y2={y + 10} style={line} markerEnd={arrow} />
                <rect x={186} y={y - 2} width={144} height={24} rx={3} style={path} />
                <text x={258} y={y + 14} textAnchor="middle" style={{ ...accent, ...mono, fontSize: 10.5 }}>
                  pof/1 {r.size} {r.root} {r.prev} {r.prevRoot}
                </text>
                <text x={192} y={y + 36} style={{ ...ink, fontSize: 10 }}>
                  {r.seals}
                </text>
                {i > 0 && (
                  <g>
                    <line x1={318} y1={y - 3} x2={318} y2={y0(i - 1) + 23} style={aline} markerEnd={blueArrow} />
                    <text x={312} y={y - 26} textAnchor="end" style={{ ...accent, fontSize: 10 }}>
                      prev
                    </text>
                  </g>
                )}
              </g>
            )
          })}
          {/* The fork: a second successor of checkpoint 3, signed by the same key. */}
          <rect x={186} y={300} width={144} height={24} rx={3} style={bad} />
          <text x={258} y={316} textAnchor="middle" style={{ ...red, ...mono, fontSize: 10.5 }}>
            pof/1 6 R6′ 3 R3
          </text>
          <path d="M186 312 H172 V68 H184" style={{ ...rline, strokeDasharray: '4 3' }} markerEnd={redArrow} />
          <text x={164} y={316} textAnchor="end" style={{ ...red, ...bold, fontSize: 10.5 }}>
            hidden second root, same key
          </text>
          <Lines
            x={10}
            y={346}
            lines={[
              <tspan key="f" style={{ ...red, ...bold }}>
                Fork: two successors of checkpoint 3.
              </tspan>,
              'V2 lists it, since the key signed it; V3 finds the',
              'same prev: fatal. Only one of R6 and R6′ can match',
              'the published leaves (V4).',
            ]}
            lh={14}
            style={{ ...ink, fontSize: 11 }}
          />
        </>
      )}
    </Frame>
  )
}

// ---- Figure 3: a claim's timeline in slots ----

function Timeline() {
  const X = { o: 76, c: 118, s: 190, brk: 244, E: 322 }
  const rowA = 112
  const rowB = 170
  const chainY = 224
  return (
    <Frame
      name="timeline"
      title="The counting rule on a slot axis: claim A, sealed before the window opens, counts; claim B, sealed after, is late."
      viewBox="0 0 340 340"
      caption="The counting rule on a slot axis (not to scale), for rule G0. A graduation at slot o brings a pool into the population; the producer may use chain data up to its information cutoff o + c; the window opens at s = o + 450 and ends at the shared endpoint E. Claim A is sealed before s and counts; claim B is late, whatever then happens. The outcome is void if the reserve averaged over the span ending at s is already below the threshold, otherwise yes if the average over the hour ending at E is below it, else no."
    >
      {({ arrow }) => (
        <>
          {/* the window [s, E), with the axis break */}
          <rect x={X.s} y={44} width={X.brk - X.s} height={chainY - 44} style={wash} />
          <rect x={X.brk + 8} y={44} width={X.E - X.brk - 8} height={chainY - 44} style={wash} />
          <text x={X.s - 6} y={24} textAnchor="end" style={{ ...muted, fontSize: 10 }}>
            counting fixed before s
          </text>
          <text x={X.s + 6} y={24} style={{ ...muted, fontSize: 10 }}>
            outcome read from the chain
          </text>
          <line x1={X.s} y1={30} x2={X.s} y2={chainY} style={axis} />
          <line x1={X.c} y1={78} x2={X.c} y2={chainY} style={dashed} />
          <text x={X.s + 8} y={60} style={{ ...ink, ...bold, fontSize: 11.5 }}>
            window [s, E)
          </text>
          {/* the span the end is averaged over */}
          <rect x={X.E - 26} y={150} width={26} height={chainY - 150} style={{ fill: 'var(--c-s1-wash)', stroke: 'var(--c-s1)', strokeWidth: 1, strokeDasharray: '2 2' }} />
          <text x={X.E - 13} y={144} textAnchor="middle" style={{ ...accent, fontSize: 10 }}>
            span
          </text>
          {/* rule */}
          <text x={10} y={86} style={{ ...ink, ...bold, fontSize: 11 }}>
            Rule
          </text>
          <rect x={56} y={76} width={10} height={10} transform="rotate(45 61 81)" style={solid} />
          <text x={72} y={85} style={{ ...ink, ...halo, fontSize: 10 }}>
            logged first
          </text>
          {/* claim A */}
          <text x={10} y={rowA + 4} style={{ ...ink, ...bold, fontSize: 11 }}>
            Claim A
          </text>
          <circle cx={128} cy={rowA} r={4.5} style={{ fill: 'var(--c-surface)', stroke: 'var(--c-s1)', strokeWidth: 1.75 }} />
          <line x1={133} y1={rowA} x2={144} y2={rowA} style={{ ...line, stroke: 'var(--c-text)' }} markerEnd={arrow} />
          <rect x={145} y={rowA - 5} width={10} height={10} style={solid} />
          <text x={128} y={rowA - 11} textAnchor="middle" style={{ ...muted, ...halo, fontSize: 9.5 }}>
            made
          </text>
          <text x={156} y={rowA - 11} textAnchor="middle" style={{ ...muted, ...halo, fontSize: 9.5 }}>
            sealed
          </text>
          <line x1={150} y1={rowA + 6} x2={150} y2={chainY} style={{ ...dashed, stroke: 'var(--c-s1)', strokeDasharray: '2 3' }} />
          <text x={X.s + 8} y={rowA + 4} style={{ ...accent, ...bold, fontSize: 11 }}>
            counted: seal slot &lt; s
          </text>
          <path d={`M128 ${rowA + 9} v3 H147 v-3 M153 ${rowA + 9} v3 H${X.s - 2} v-3`} style={{ ...line, strokeWidth: 1 }} />
          <text x={137} y={rowA + 24} textAnchor="middle" style={{ ...muted, ...halo, fontSize: 9 }}>
            seal delay
          </text>
          <text x={172} y={rowA + 36} textAnchor="middle" style={{ ...muted, ...halo, fontSize: 9 }}>
            margin
          </text>
          {/* claim B */}
          <text x={10} y={rowB + 4} style={{ ...ink, ...bold, fontSize: 11 }}>
            Claim B
          </text>
          <circle cx={138} cy={rowB} r={4.5} style={{ fill: 'var(--c-surface)', stroke: 'var(--c-s1)', strokeWidth: 1.75 }} />
          <line x1={143} y1={rowB} x2={207} y2={rowB} style={{ ...line, stroke: 'var(--c-text)' }} markerEnd={arrow} />
          <rect x={208} y={rowB - 5} width={10} height={10} style={{ fill: 'var(--c-surface)', stroke: 'var(--st-critical)', strokeWidth: 2 }} />
          <text x={138} y={rowB - 11} textAnchor="middle" style={{ ...muted, ...halo, fontSize: 9.5 }}>
            made
          </text>
          <text x={213} y={rowB - 11} textAnchor="middle" style={{ ...red, fontSize: 9.5 }}>
            sealed
          </text>
          <Lines x={223} y={rowB + 16} lines={['late, not counted:', 'seal slot ≥ s']} lh={12} style={{ ...red, ...bold, ...halo, fontSize: 10.5 }} />
          <line x1={213} y1={rowB + 6} x2={213} y2={chainY} style={{ ...rline, strokeWidth: 1, strokeDasharray: '2 3' }} />
          {/* the chain's slot axis */}
          <text x={10} y={chainY + 4} style={{ ...ink, ...bold, fontSize: 11 }}>
            Chain
          </text>
          <line x1={52} y1={chainY} x2={X.brk} y2={chainY} style={axis} />
          <line x1={X.brk + 8} y1={chainY} x2={334} y2={chainY} style={axis} markerEnd={arrow} />
          <path d={`M${X.brk - 3} ${chainY + 6} L${X.brk + 1} ${chainY - 6} M${X.brk + 6} ${chainY + 6} L${X.brk + 10} ${chainY - 6}`} style={axis} />
          {[X.o, X.c, X.s, X.E].map((x) => (
            <line key={x} x1={x} y1={chainY - 5} x2={x} y2={chainY + 5} style={axis} />
          ))}
          <Lines x={X.o} y={chainY + 18} lines={[<tspan key="o" style={bold}>o</tspan>, 'graduation']} lh={12} anchor="middle" style={{ ...ink, fontSize: 10 }} />
          <Lines x={X.c} y={chainY + 18} lines={[<tspan key="c" style={bold}>o + c</tspan>, 'cutoff']} lh={12} anchor="middle" style={{ ...ink, fontSize: 10 }} />
          <Lines x={X.s} y={chainY + 18} lines={[<tspan key="s" style={bold}>s = o + 450</tspan>, 'window opens']} lh={12} anchor="middle" style={{ ...ink, fontSize: 10 }} />
          <Lines x={336} y={chainY + 18} lines={[<tspan key="e" style={bold}>E = o + 216,450</tspan>, 'shared endpoint']} lh={12} anchor="end" style={{ ...ink, fontSize: 10 }} />
          {/* offsets */}
          <path d={`M${X.o} ${chainY + 40} v4 H${X.s - 2} v-4`} style={line} />
          <path d={`M${X.s + 2} ${chainY + 40} v4 H${X.E} v-4`} style={line} />
          <text x={(X.o + X.s) / 2} y={chainY + 58} textAnchor="middle" style={{ ...ink, ...mono, fontSize: 9 }}>
            start_offset 450
          </text>
          <text x={(X.o + X.s) / 2} y={chainY + 70} textAnchor="middle" style={{ ...muted, fontSize: 9.5 }}>
            about 3 minutes
          </text>
          <text x={(X.s + X.E) / 2} y={chainY + 58} textAnchor="middle" style={{ ...ink, ...mono, fontSize: 9 }}>
            horizon 216,000
          </text>
          <text x={(X.s + X.E) / 2} y={chainY + 70} textAnchor="middle" style={{ ...muted, fontSize: 9.5 }}>
            about 24 hours
          </text>
          <Lines
            x={10}
            y={chainY + 92}
            lines={[
              <tspan key="v">
                <tspan style={bold}>void</tspan> if the reserve averaged over the span ending at s
              </tspan>,
              <tspan key="y">
                is below Θ; otherwise <tspan style={bold}>yes</tspan> if the average over the 9,000
              </tspan>,
              <tspan key="n">
                slots ending at E is below Θ, else <tspan style={bold}>no</tspan>
              </tspan>,
            ]}
            lh={13}
            style={{ ...ink, fontSize: 10.5 }}
          />
        </>
      )}
    </Frame>
  )
}

// ---- Figure 4: the reserve predicate ----

function Reserve() {
  const B0 = 44
  const TH = 172
  const BASE = 214
  // The vault's balance, a step function of slots (x, y), with the axis break between 168 and 184.
  const steps1 = 'M40 44 H56 V72 H76 V92 H104 V104 H136 V114 H168'
  const steps2 = 'M184 122 H214 V130 H244 V138 H306 V196 H312 V138 H332'
  return (
    <Frame
      name="reserve"
      title="The reserve predicate: the vault's balance as a step function of slots, averaged over the span ending at each boundary and compared with Θ, 10% of the graduation deposit."
      viewBox="0 0 340 380"
      caption="The reserve predicate. The vault’s balance is a step function of slots. At each boundary it is averaged over the span of up to 9,000 slots ending there and compared with Θ, 10% of the graduation deposit. A one-slot drain just before the endpoint moves the average by 1/9,000 of its depth and does not flip the result. With no transaction after the span, the last balance is checked against the vault’s current balance; a missing balance is unknown, never zero."
    >
      {({ arrow, redArrow }) => (
        <>
          {/* the two spans */}
          <rect x={40} y={30} width={36} height={BASE - 30} style={wash} />
          <rect x={250} y={30} width={60} height={BASE - 30} style={wash} />
          <text x={40} y={24} style={{ ...accent, fontSize: 10 }}>
            void check
          </text>
          <text x={310} y={24} textAnchor="end" style={{ ...accent, fontSize: 10 }}>
            span: 9,000 slots ending at E
          </text>
          {/* axes */}
          <line x1={30} y1={BASE} x2={30} y2={28} style={axis} markerEnd={arrow} />
          <line x1={30} y1={BASE} x2={170} y2={BASE} style={axis} />
          <line x1={182} y1={BASE} x2={336} y2={BASE} style={axis} markerEnd={arrow} />
          <path d={`M167 ${BASE + 6} L171 ${BASE - 6} M176 ${BASE + 6} L180 ${BASE - 6}`} style={axis} />
          <text x={18} y={130} textAnchor="middle" transform={`rotate(-90 18 130)`} style={{ ...muted, fontSize: 10 }}>
            vault SOL
          </text>
          <text x={336} y={BASE - 6} textAnchor="end" style={{ ...muted, fontSize: 10 }}>
            slot
          </text>
          {/* B0 and the threshold */}
          <line x1={30} y1={B0} x2={334} y2={B0} style={{ ...dashed, strokeDasharray: '1.5 3' }} />
          <text x={332} y={B0 - 5} textAnchor="end" style={{ ...ink, ...halo, fontSize: 10 }}>
            B₀, the deposit stated at graduation
          </text>
          <line x1={30} y1={TH} x2={334} y2={TH} style={{ ...rline, strokeWidth: 1.25, strokeDasharray: '6 4' }} />
          <text x={84} y={TH - 6} style={{ ...red, ...halo, fontSize: 10.5 }}>
            Θ = 10% of B₀
          </text>
          {/* the balance */}
          <path d={steps1} style={{ ...aline, strokeWidth: 2 }} />
          <path d={steps2} style={{ ...aline, strokeWidth: 2 }} />
          {/* the averages */}
          <line x1={40} y1={66} x2={76} y2={66} style={{ stroke: 'var(--c-text)', strokeWidth: 1.5, strokeDasharray: '2 2' }} />
          <Lines x={82} y={60} lines={['average above Θ:', 'not void']} lh={12} style={{ ...ink, ...halo, fontSize: 10 }} />
          <line x1={250} y1={140} x2={310} y2={140} style={{ stroke: 'var(--c-text)', strokeWidth: 1.5, strokeDasharray: '2 2' }} />
          <Lines x={244} y={92} lines={['average over the', 'span: above Θ']} lh={12} anchor="end" style={{ ...ink, ...halo, fontSize: 10 }} />
          <line x1={246} y1={104} x2={262} y2={136} style={{ stroke: 'var(--c-text-2)', strokeWidth: 1 }} />
          {/* the drain */}
          <Lines x={246} y={186} lines={['a drain in slot E − 1,', 'refilled after E']} lh={12} anchor="end" style={{ ...red, ...halo, fontSize: 10 }} />
          <line x1={248} y1={190} x2={302} y2={194} style={{ ...rline, strokeWidth: 1.25 }} markerEnd={redArrow} />
          {/* ticks */}
          {[
            [40, 'o'],
            [76, 's'],
            [310, 'E'],
          ].map(([x, t]) => (
            <g key={t}>
              <line x1={x} y1={BASE - 4} x2={x} y2={BASE + 4} style={axis} />
              <text x={x} y={BASE + 17} textAnchor="middle" style={{ ...ink, ...bold, fontSize: 11 }}>
                {t}
              </text>
            </g>
          ))}
          {/* draft 1 against draft 2 */}
          <rect x={10} y={244} width={320} height={50} rx={4} style={box} />
          <text x={20} y={262} style={{ ...ink, fontSize: 10.5 }}>
            <tspan style={{ ...red, ...bold }}>One slot at E</tspan> (draft 1): below Θ, so <tspan style={bold}>yes</tspan>
          </text>
          <text x={20} y={278} style={{ ...ink, fontSize: 10.5 }}>
            <tspan style={bold}>Average over the span</tspan> (draft 2): the drain moves it
          </text>
          <text x={20} y={290} style={{ ...ink, fontSize: 10.5 }}>
            by 1/9,000 of its depth; above Θ, so <tspan style={bold}>no</tspan>
          </text>
          <Lines
            x={10}
            y={316}
            lines={[
              'Every vault transaction in a span is listed and its balances',
              'chained; with no later transaction, the last balance must',
              'equal the vault’s current balance. A missing balance is',
              'unknown, never zero.',
            ]}
            lh={13}
            style={{ ...muted, fontSize: 10.5 }}
          />
        </>
      )}
    </Frame>
  )
}

// ---- Figure 5: the coverage ladder ----

function Ladder() {
  const members: { n: string; entry: string; entryBad?: boolean; status: string; statusBad?: boolean }[] = [
    { n: '1', entry: 'before R’s range', status: 'not eligible' },
    { n: '2', entry: 'claim', status: 'counted, scored' },
    { n: '3', entry: 'claim', status: 'counted, scored' },
    { n: '4', entry: 'not listed', entryBad: true, status: 'missed', statusBad: true },
    { n: '5', entry: 'skip: missed', status: 'no claim' },
    { n: '6', entry: 'claim', status: 'late' },
    { n: '7', entry: 'claim', status: 'counted, unresolvable' },
    { n: '8', entry: 'claim', status: 'counted, scored' },
    { n: '9', entry: 'claim', status: 'counted, void' },
    { n: '10', entry: 'claim', status: 'counted, scored' },
  ]
  const rungs: [string, number][] = [
    ['population', 10],
    ['eligible', 9],
    ['listed', 8],
    ['claimed', 7],
    ['counted', 6],
    ['resolved', 5],
    ['scored', 4],
  ]
  const top = 50
  const rowH = 17
  const ladderY = top + (members.length + 2) * rowH + 34
  return (
    <Frame
      name="ladder"
      narrow
      title="The coverage ladder for one rule, in an example with ten members: population 10, eligible 9, listed 8, claimed 7, counted 6, resolved 5, scored 4."
      viewBox={`0 0 340 ${ladderY + 7 * 22 + 70}`}
      caption="The coverage ladder for one rule, in an example with ten members. The verifier enumerates the members over the reader’s audit interval, whether or not the producer covered them, and compares the producer’s coverage entries for the rule. Each rung keeps the members that pass one more test. Scores describe the scored rung only, and every other rule on the population is shown beside this one."
    >
      {() => (
        <>
          <text x={10} y={16} style={{ ...ink, ...bold }}>
            Population from the chain, and rule R’s coverage
          </text>
          <text x={10} y={30} style={{ ...muted, fontSize: 10.5 }}>
            members in the reader’s audit interval (shaded)
          </text>
          <text x={52} y={top - 6} style={{ ...muted, fontSize: 9.5 }}>
            coverage entry for R
          </text>
          <text x={196} y={top - 6} style={{ ...muted, fontSize: 9.5 }}>
            what the verifier finds
          </text>
          <rect x={10} y={top} width={320} height={members.length * rowH + 4} rx={3} style={wash} />
          {members.map((m, i) => {
            const y = top + 4 + i * rowH
            return (
              <g key={m.n}>
                <circle cx={26} cy={y + 7} r={7.5} style={solid} />
                <text x={26} y={y + 10.5} textAnchor="middle" style={{ ...onSolid, ...bold, fontSize: 9 }}>
                  {m.n}
                </text>
                <rect x={48} y={y} width={120} height={14} rx={2} style={m.entryBad ? bad : m.entry === 'claim' ? chip : { ...box, stroke: 'none', fill: 'none' }} />
                <text x={56} y={y + 10.5} style={{ ...(m.entryBad ? red : m.entry === 'claim' ? accent : muted), fontSize: 10 }}>
                  {m.entry}
                </text>
                <text x={196} y={y + 10.5} style={{ ...(m.statusBad ? red : ink), fontSize: 10.5 }}>
                  {m.status}
                </text>
              </g>
            )
          })}
          {/* outside the interval, and a phantom */}
          {(() => {
            const y = top + 10 + members.length * rowH
            return (
              <g>
                <circle cx={26} cy={y + 7} r={7.5} style={{ fill: 'var(--c-surface)', stroke: 'var(--c-s1)', strokeWidth: 1.25, strokeDasharray: '2 2' }} />
                <text x={48} y={y + 10.5} style={{ ...muted, fontSize: 10 }}>
                  outside the interval: not in the population
                </text>
                <rect x={48} y={y + rowH} width={120} height={14} rx={2} style={bad} />
                <text x={56} y={y + rowH + 10.5} style={{ ...red, fontSize: 10 }}>
                  listed, not a member
                </text>
                <text x={196} y={y + rowH + 10.5} style={{ ...red, fontSize: 10.5 }}>
                  phantom
                </text>
              </g>
            )
          })()}
          <text x={10} y={ladderY - 10} style={{ ...ink, ...bold }}>
            The coverage ladder for rule R
          </text>
          {rungs.map(([r, n], i) => {
            const y = ladderY + i * 22
            const w = (n / 10) * 320
            const k = Math.min(5, i < 2 ? 1 : i < 4 ? 2 : i < 5 ? 3 : i < 6 ? 4 : 5)
            return (
              <g key={r}>
                <rect x={10} y={y} width={w} height={19} style={{ fill: `var(--c-seq-${k})` }} />
                <text x={18} y={y + 13.5} style={{ fill: `var(--c-seq-${k}-ink)`, fontSize: 11 }}>
                  <tspan style={bold}>{r}</tspan> {n}
                </text>
              </g>
            )
          })}
          <rect x={10} y={ladderY + 7 * 22 + 6} width={320} height={56} rx={4} style={hot} />
          <Lines
            x={20}
            y={ladderY + 7 * 22 + 24}
            lines={[
              <tspan key="h" style={bold}>
                In the record
              </tspan>,
              'scores over the 4 scored members; rate = scored /',
              'eligible = 4/9; every sibling rule shown beside it',
            ]}
            lh={13}
            style={{ ...ink, fontSize: 10.5 }}
          />
        </>
      )}
    </Frame>
  )
}

// ---- Figure 6: from claims to scores ----

function Scoring() {
  const steps: { n: string; t: string[]; s: string; strong?: boolean }[] = [
    { n: '1', t: ['malformed, or origin not a', 'member'], s: 'malformed' },
    { n: '2', t: ['subject outside the rule’s', 'range or the audit interval'], s: 'outside' },
    { n: '3', t: ['index below count_from_index'], s: 'before_count' },
    { n: '4', t: ['select first, and an earlier', 'claim about the subject'], s: 'superseded' },
    { n: '5', t: ['no anchor covers it yet'], s: 'unsealed' },
    { n: '6', t: ['seal slot ≥ window start s'], s: 'late', strong: true },
  ]
  const y0 = 40
  const rh = 32
  const counted = y0 + steps.length * rh + 6
  const res = counted + 64
  const boxes = res + 96
  return (
    <Frame
      name="scoring"
      narrow
      title="From claims to scores: each claim gets one status, checked in order; only scored claims enter the scores, and each status maps to a rung of the ladder."
      viewBox={`0 0 340 ${boxes + 312}`}
      caption="From claims to scores, for one rule. Each claim gets one status, checked in order; the first six depend only on its index, its subject’s population slot, its seal slot and its stated start. A counted claim is pending until its window ends and is then resolved from the chain. Only scored claims enter the scores, and each status maps to a rung of the ladder shown beside them."
    >
      {({ arrow }) => (
        <>
          <rect x={10} y={4} width={320} height={24} rx={4} style={path} />
          <text x={20} y={20} style={{ ...ink, ...bold }}>
            Claims citing rule R, in log order
          </text>
          <line x1={24} y1={28} x2={24} y2={res + 44} style={{ stroke: 'var(--c-text)', strokeWidth: 1.25 }} />
          {steps.map((st, i) => {
            const y = y0 + i * rh
            return (
              <g key={st.n}>
                <Badge x={24} y={y + 8} n={st.n} />
                <Lines x={38} y={y + 7} lines={st.t} lh={12} style={{ ...ink, ...(st.strong ? bold : {}), fontSize: 10.5 }} />
                <line x1={208} y1={y + 8} x2={226} y2={y + 8} style={line} markerEnd={arrow} />
                <rect x={228} y={y - 2} width={102} height={20} rx={2} style={bad} />
                <text x={279} y={y + 12} textAnchor="middle" style={{ ...red, ...mono, fontSize: 10 }}>
                  {st.s}
                </text>
              </g>
            )
          })}
          <text x={330} y={counted + 4} textAnchor="end" style={{ ...red, fontSize: 10.5 }}>
            not counted
          </text>
          <line x1={10} y1={counted - 8} x2={220} y2={counted - 8} style={{ ...aline, strokeWidth: 1.25 }} />
          <text x={38} y={counted + 10} style={{ ...accent, ...bold, fontSize: 11 }}>
            counted (a rung of the ladder)
          </text>
          <Badge x={24} y={counted + 30} n="7" />
          <text x={38} y={counted + 34} style={{ ...ink, fontSize: 10.5 }}>
            chain not yet past the window
          </text>
          <line x1={208} y1={counted + 30} x2={226} y2={counted + 30} style={line} markerEnd={arrow} />
          <rect x={228} y={counted + 20} width={102} height={20} rx={2} style={{ ...box, stroke: 'var(--c-text)' }} />
          <text x={279} y={counted + 34} textAnchor="middle" style={{ ...ink, ...mono, fontSize: 10 }}>
            pending
          </text>
          <Badge x={24} y={res + 28} n="8" />
          <Lines x={38} y={res + 20} lines={['resolve from the chain on', 'every endpoint, with', 'agreement (V8)']} lh={12} style={{ ...ink, fontSize: 10.5 }} />
          <path d={`M196 ${res + 28} H212 M212 ${res + 4} V${res + 52} M212 ${res + 4} H226 M212 ${res + 28} H226 M212 ${res + 52} H226`} style={line} />
          {['void', 'unresolvable', 'scored'].map((t, i) => (
            <g key={t}>
              <rect x={228} y={res - 6 + i * 24} width={102} height={20} rx={2} style={t === 'scored' ? solid : { ...box, stroke: 'var(--c-text)' }} />
              <text x={279} y={res + 8 + i * 24} textAnchor="middle" style={{ ...(t === 'scored' ? { ...onSolid, ...bold } : ink), ...mono, fontSize: 10 }}>
                {t}
              </text>
            </g>
          ))}
          <text x={330} y={res + 78} textAnchor="end" style={{ ...accent, fontSize: 10 }}>
            o = 1 if yes, 0 if no
          </text>
          {/* the scores */}
          <rect x={10} y={boxes} width={320} height={176} rx={4} style={path} />
          <text x={20} y={boxes + 18} style={{ ...ink, ...bold }}>
            Scored claims with <tspan style={mono}>p_ppm</tspan>
          </text>
          <Lines
            x={20}
            y={boxes + 36}
            lh={14}
            style={{ ...ink, fontSize: 10.5 }}
            lines={[
              'p = p_ppm / 10⁶',
              <tspan key="b">
                <tspan style={bold}>Brier</tspan> BS = mean of (p − o)²
              </tspan>,
              <tspan key="l">
                <tspan style={bold}>Log</tspan> LS = mean of ln(p if o = 1, else 1 − p)
              </tspan>,
              <tspan key="r">
                <tspan style={bold}>Base rate</tspan> b = mean of o
              </tspan>,
              <tspan key="bs">
                <tspan style={bold}>Brier skill</tspan> 1 − BS / (b(1 − b))
              </tspan>,
              <tspan key="ls">
                <tspan style={bold}>Log skill</tspan> 1 − LS / (b ln b + (1 − b) ln(1 − b))
              </tspan>,
              <tspan key="c">
                <tspan style={bold}>Calibration</tspan> ten bins of p:
              </tspan>,
              'bin k = min(9, ⌊p_ppm / 100,000⌋)',
              <tspan key="m">
                <tspan style={bold}>Murphy</tspan> reliability, resolution, uncertainty
              </tspan>,
            ]}
          />
          <rect x={10} y={boxes + 186} width={320} height={58} rx={4} style={path} />
          <text x={20} y={boxes + 204} style={{ ...ink, ...bold }}>
            Scored claims with a <tspan style={mono}>label</tspan>
          </text>
          <Lines
            x={20}
            y={boxes + 220}
            lh={14}
            style={{ ...ink, fontSize: 10.5 }}
            lines={[
              'TP, FP, TN, FN; accuracy',
              <tspan key="p">
                <tspan style={bold}>Peirce</tspan> TP/(TP + FN) − FP/(FP + TN)
              </tspan>,
            ]}
          />
          <rect x={10} y={boxes + 254} width={320} height={56} rx={4} style={solid} />
          <Lines
            x={20}
            y={boxes + 272}
            lh={13}
            style={{ ...onSolid, fontSize: 10.5 }}
            lines={[
              <tspan key="h" style={bold}>
                Record, per rule
              </tspan>,
              'the assurance state; every status count; every score',
              'beside the ladder and every other rule on the population',
            ]}
          />
        </>
      )}
    </Frame>
  )
}

// ---- Figure 7: the evaluated producer's rules ----

function Rules() {
  const E = 318
  const rows = [
    { name: 'G0', sub: 'verdict label + model M0', cut: 40, cutL: 'o + 150', open: 56, text: 'window opens o + 450' },
    { name: 'G15', sub: 'model M15', cut: 80, cutL: 'o + 2,250', open: 98, text: 'window opens o + 2,700' },
    { name: 'S2 (optional)', sub: 'LLM agent, 1 in 16 graduates', cut: 130, cutL: 'o + 6,750', open: 150, text: 'window opens o + 9,000' },
    { name: 'S2-twin (optional)', sub: 'model M60, every graduate', cut: 130, cutL: null, open: 150, text: 'same cutoff and window as S2' },
  ]
  const y0 = (i: number) => 36 + i * 62
  const axisY = y0(rows.length) + 6
  return (
    <Frame
      name="rules"
      title="The four rules on one graduate's timeline: G0, G15 and the optional S2 and S2-twin, each with an information cutoff, a later window start and the shared endpoint."
      viewBox={`0 0 340 ${axisY + 44}`}
      caption="The four rules on one graduate’s timeline (not to scale). Each has an information cutoff, a later window start and the shared endpoint E, so two rules scored on one subject forecast the same event. G0 carries the verdict’s label and model M0’s probability, G15 model M15’s; the optional S2 arm pairs the LLM agent, on a sample, with model M60 at the same cutoff. Every baseline uses its rule’s cutoff."
    >
      {({ arrow }) => (
        <>
          <line x1={150} y1={6} x2={150} y2={18} style={dashed} />
          <text x={157} y={16} style={{ ...ink, fontSize: 10.5 }}>
            information cutoff
          </text>
          <rect x={256} y={6} width={9} height={9} style={solid} />
          <text x={270} y={15} style={{ ...ink, fontSize: 10.5 }}>
            claim sealed
          </text>
          <line x1={E} y1={28} x2={E} y2={axisY} style={{ stroke: 'var(--c-text)', strokeWidth: 2 }} />
          {rows.map((r, i) => {
            const y = y0(i)
            return (
              <g key={r.name}>
                <text x={10} y={y} style={{ ...ink, ...bold, fontSize: 11.5 }}>
                  {r.name} <tspan style={{ ...muted, fontWeight: 400, fontSize: 10.5 }}>{r.sub}</tspan>
                </text>
                <line x1={r.cut} y1={y + 6} x2={r.cut} y2={y + 34} style={dashed} />
                <rect x={(r.cut + r.open) / 2 - 4.5} y={y + 15.5} width={9} height={9} style={solid} />
                <rect x={r.open} y={y + 9} width={E - r.open} height={22} style={hot} />
                <text x={r.open + 8} y={y + 24} style={{ ...ink, fontSize: 10.5 }}>
                  {r.text}
                </text>
                {r.cutL && (
                  <text x={r.cut} y={y + 45} textAnchor="middle" style={{ ...muted, ...mono, fontSize: 9 }}>
                    {r.cutL}
                  </text>
                )}
              </g>
            )
          })}
          <line x1={10} y1={axisY} x2={226} y2={axisY} style={axis} />
          <line x1={236} y1={axisY} x2={334} y2={axisY} style={axis} markerEnd={arrow} />
          <path d={`M222 ${axisY + 6} L226 ${axisY - 6} M231 ${axisY + 6} L235 ${axisY - 6}`} style={axis} />
          <line x1={24} y1={axisY - 5} x2={24} y2={axisY + 5} style={axis} />
          <Lines x={24} y={axisY + 18} lines={[<tspan key="o" style={bold}>o</tspan>, 'graduation']} lh={12} anchor="middle" style={{ ...ink, fontSize: 10 }} />
          <Lines x={336} y={axisY + 18} lines={[<tspan key="e" style={bold}>E = o + 216,450</tspan>, 'reserve_below decided']} lh={12} anchor="end" style={{ ...ink, fontSize: 10 }} />
          <text x={336} y={axisY - 6} textAnchor="end" style={{ ...muted, fontSize: 10 }}>
            slot
          </text>
        </>
      )}
    </Frame>
  )
}

// ---- the guide's diagrams ----

function Merkle() {
  const leaves = [38, 104, 170, 236, 302]
  const node = (x: number, y: number, label: string, style: CSSProperties) => (
    <g>
      <rect x={x - 25} y={y - 12} width={50} height={24} rx={4} style={style} />
      <text x={x} y={y + 4} textAnchor="middle" style={{ ...ink, ...mono, fontSize: 10.5 }}>
        {label}
      </text>
    </g>
  )
  const edge = (x1: number, y1: number, x2: number, y2: number) => <line x1={x1} y1={y1} x2={x2} y2={y2} style={{ ...line, stroke: 'var(--c-axis)' }} />
  return (
    <Frame
      name="merkle"
      title="The Merkle tree of five entries, with the three hashes that prove entry 3 is in it."
      viewBox="0 0 340 232"
      caption="The tree of five entries (RFC 6962). To show that entry 3 is in it, the log hands out three hashes (outlined): anyone hashes up from entry 3 and must reach the root the signed checkpoint states."
    >
      {() => (
        <>
          {edge(38, 168, 71, 132)}
          {edge(104, 168, 71, 132)}
          {edge(170, 168, 203, 132)}
          {edge(236, 168, 203, 132)}
          {edge(71, 108, 137, 76)}
          {edge(203, 108, 137, 76)}
          {edge(137, 52, 220, 24)}
          {edge(302, 168, 220, 24)}
          {node(220, 14, 'root', box)}
          {node(137, 64, 'h 0–3', box)}
          {node(71, 120, 'h 0–1', path)}
          {node(203, 120, 'h 2–3', box)}
          {leaves.map((x, i) => (
            <g key={i}>
              <rect x={x - 26} y={168} width={52} height={28} rx={4} style={i === 3 ? hot : i === 2 || i === 4 ? path : box} />
              <text x={x} y={186} textAnchor="middle" style={{ ...ink, fontSize: 11.5 }}>
                entry {i}
              </text>
            </g>
          ))}
          <g transform="translate(10 214)">
            <rect x={0} y={-9} width={12} height={10} rx={2} style={hot} />
            <text x={18} y={0} style={{ ...muted, fontSize: 11 }}>
              the entry proved
            </text>
            <rect x={122} y={-9} width={12} height={10} rx={2} style={path} />
            <text x={140} y={0} style={{ ...muted, fontSize: 11 }}>
              its proof: three hashes
            </text>
          </g>
        </>
      )}
    </Frame>
  )
}

// ---- the chart ----

const W = 340
const H = 212
const M = { l: 40, r: 14, t: 14, b: 36 }
const PW = W - M.l - M.r
const PH = H - M.t - M.b
const Y_MAX = 0.25
const xOf = (b: number) => M.l + b * PW
const yOf = (v: number) => M.t + PH - (v / Y_MAX) * PH
const brier = (b: number) => b * (1 - b)
const pct = (b: number) => `${Math.round(b * 100)}%`
const CURVE = Array.from({ length: 101 }, (_, i) => i / 100)
  .map((b, i) => `${i ? 'L' : 'M'}${xOf(b).toFixed(2)} ${yOf(brier(b)).toFixed(2)}`)
  .join(' ')

/** The Brier score of always forecasting the base rate, by base rate: b(1 − b). */
function BrierChart() {
  const [at, setAt] = useState<number | null>(null)
  const id = useId().replace(/:/g, '')
  const set = (b: number) => setAt(Math.max(0, Math.min(1, Math.round(b * 100) / 100)))
  const tip = at == null ? null : { x: xOf(at), y: yOf(brier(at)) }
  return (
    <figure className="mx-auto flex w-full max-w-[460px] flex-col gap-2 py-1" data-figure="brier">
      <p className="text-sm font-medium" id={`${id}-t`}>
        Brier score of always forecasting the base rate
      </p>
      <div className="relative">
        <svg
          viewBox={`0 0 ${W} ${H}`}
          role="img"
          aria-labelledby={`${id}-t`}
          aria-describedby={`${id}-d`}
          tabIndex={0}
          className="h-auto w-full touch-none outline-none focus-visible:outline-2 focus-visible:outline-offset-2"
          style={{ fontFamily: 'var(--font-text)', fontSize: 11 }}
          onPointerMove={(e) => {
            const r = e.currentTarget.getBoundingClientRect()
            set(((e.clientX - r.left) * (W / r.width) - M.l) / PW)
          }}
          onPointerLeave={() => setAt(null)}
          onKeyDown={(e) => {
            if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') {
              e.preventDefault()
              set((at ?? 0.8) + (e.key === 'ArrowRight' ? 0.05 : -0.05))
            }
            if (e.key === 'Escape') setAt(null)
          }}
          onBlur={() => setAt(null)}
          data-testid="pof-brier"
        >
          {[0, 0.05, 0.1, 0.15, 0.2, 0.25].map((v) => (
            <g key={v}>
              <line x1={M.l} x2={W - M.r} y1={yOf(v)} y2={yOf(v)} style={v === 0 ? { stroke: 'var(--c-axis)', strokeWidth: 1 } : grid} />
              <text x={M.l - 6} y={yOf(v) + 3.5} textAnchor="end" className="num" style={muted}>
                {v.toFixed(2)}
              </text>
            </g>
          ))}
          {[0, 0.25, 0.5, 0.75, 1].map((b) => (
            <text key={b} x={xOf(b)} y={H - M.b + 15} textAnchor="middle" className="num" style={muted}>
              {pct(b)}
            </text>
          ))}
          <text x={M.l + PW / 2} y={H - 4} textAnchor="middle" style={muted}>
            base rate: share of claims where the event happened
          </text>
          <path d={`${CURVE} L${xOf(1)} ${yOf(0)} L${xOf(0)} ${yOf(0)} Z`} style={{ fill: 'var(--c-s1-wash)' }} />
          <path d={CURVE} style={{ fill: 'none', stroke: 'var(--c-s1)', strokeWidth: 2, strokeLinejoin: 'round', strokeLinecap: 'round' }} />
          {/* The marked point: an event as common as 80%, forecast at 80% for every subject. */}
          <circle cx={xOf(0.8)} cy={yOf(0.16)} r={4.5} style={{ fill: 'var(--c-s1)', stroke: 'var(--c-surface)', strokeWidth: 2 }} />
          {/* Its label sits under the curve, inside the wash, with a short leader to the point. */}
          <line x1={xOf(0.8) - 3} y1={yOf(0.16) + 5} x2={xOf(0.8) - 9} y2={yOf(0.16) + 12} style={{ stroke: 'var(--c-text-2)', strokeWidth: 1 }} />
          <text x={xOf(0.8) - 12} y={yOf(0.16) + 22} textAnchor="end" style={{ ...ink, fontWeight: 600 }}>
            80% for every claim: 0.16
          </text>
          <text x={xOf(0.8) - 12} y={yOf(0.16) + 35} textAnchor="end" style={muted}>
            and a skill of 0
          </text>
          {tip && (
            <g pointerEvents="none">
              <line x1={tip.x} x2={tip.x} y1={M.t} y2={M.t + PH} style={{ stroke: 'var(--c-axis)', strokeWidth: 1 }} />
              <circle cx={tip.x} cy={tip.y} r={4.5} style={{ fill: 'var(--c-s1)', stroke: 'var(--c-surface)', strokeWidth: 2 }} />
            </g>
          )}
        </svg>
        {tip && at != null && (
          <div
            role="status"
            className="pointer-events-none absolute top-1 z-10 rounded-[3px] border border-line bg-card px-2 py-1 text-xs shadow-sm"
            style={{ left: `${(tip.x / W) * 100}%`, translate: at > 0.6 ? '-105% 0' : '5% 0' }}
            data-testid="pof-brier-tip"
          >
            <span className="num font-semibold">{brier(at).toFixed(4)}</span> <span className="text-muted">at a base rate of {pct(at)}</span>
          </div>
        )}
      </div>
      <figcaption id={`${id}-d`} className="text-xs leading-relaxed text-muted">
        Forecasting the base rate for every claim scores b(1 − b) and has no skill. Where the event is common, that score looks good (0.16 at a base rate of
        80%), which is why Proof of Foresight reports skill against the base rate of the very claims scored, never the bare score alone.
      </figcaption>
      <details className="text-xs">
        <summary className="cursor-pointer text-muted">Table view</summary>
        <table className="mt-2 text-xs">
          <thead className="text-left text-muted">
            <tr>
              <th className="pr-6 font-medium">Base rate</th>
              <th className="font-medium">Brier score</th>
            </tr>
          </thead>
          <tbody>
            {Array.from({ length: 11 }, (_, i) => i / 10).map((b) => (
              <tr key={b} className="border-t border-line">
                <td className="num py-0.5 pr-6">{pct(b)}</td>
                <td className="num py-0.5">{brier(b).toFixed(2)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </details>
    </figure>
  )
}

// ---- callouts that follow the settings ----

function Callout({ name, children }: { name: string; children: ReactNode }) {
  return (
    <div className="flex max-w-[74ch] flex-col gap-1.5 rounded-[3px] border-l-2 bg-surface px-4 py-3 text-sm" style={{ borderColor: 'var(--st-warning)' }} data-figure={name}>
      {children}
    </div>
  )
}

export function BrainStatus() {
  if (BRAIN_LOG_LIVE)
    return (
      <Callout name="brain-status">
        <p>
          <strong className="font-semibold">The Brain’s log is live.</strong> Origin <C>{BRAIN_ORIGIN}</C>, files at <a href={BRAIN_LOG_URL}>{BRAIN_LOG_URL}</a>.
        </p>
      </Callout>
    )
  return (
    <Callout name="brain-status">
      <p>
        <strong className="font-semibold">The Brain’s pof/1 log is being built.</strong> Its checks are already sealed on Solana mainnet under its first scheme,
        mb-anchor/1, since 21 December 2026 (<a href="#/proofs">Proofs</a>); the pof/1 log, with its rules, claims and coverage, comes next, so the examples on these
        pages use test logs. It will be at origin <C>{BRAIN_ORIGIN}</C>, with its files at <C>{BRAIN_LOG_URL}</C>. Its counted totals start the day that log starts
        sealing: nothing earlier counts.
      </p>
    </Callout>
  )
}

export function RepoStatus() {
  return (
    <Callout name="repo-status">
      {POF_REPO_PUBLIC ? (
        <p>
          The specification, the pump.fun profile, the rationale, the test vectors, the reference verifiers and the conformance suite are in the protocol’s repository:{' '}
          <a href={POF_REPO} target="_blank" rel="noreferrer">
            {POF_REPO.replace('https://', '')}
          </a>
          .
        </p>
      ) : (
        <p>
          The specification, the pump.fun profile, the rationale, the test vectors, the reference verifiers and the conformance suite live in the protocol’s repository,{' '}
          <C>{POF_REPO.replace('https://', '')}</C>, which is private for now and opens to the public later. Until then this site shows the specification and the
          profile as they stand there.
        </p>
      )}
    </Callout>
  )
}

/** A figure by its name (pof.ts lists them). */
export function Figure({ name }: { name: FigureName }) {
  const all: Record<FigureName, () => ReactNode> = {
    overview: () => <Overview />,
    'memo-chain': () => <MemoChain />,
    timeline: () => <Timeline />,
    reserve: () => <Reserve />,
    ladder: () => <Ladder />,
    scoring: () => <Scoring />,
    rules: () => <Rules />,
    merkle: () => <Merkle />,
    brier: () => <BrierChart />,
    'brain-status': () => <BrainStatus />,
    'repo-status': () => <RepoStatus />,
  }
  return <>{all[name]()}</>
}
