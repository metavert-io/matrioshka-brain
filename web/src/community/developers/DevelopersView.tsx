// Developers (#/developers[/<page>]): the ten pages (developers.ts names
// them), with their own list of pages beside them on a wide screen and above
// them on a phone. Overview; Data API, Live stream and Community API (each
// with its part of the OpenAPI reference, Reference.tsx); MCP for agents;
// Ownership map (OwnershipDocs.tsx);
// Verifying proofs (with this site's anchoring as it is now); Example code
// (Murmuration and short examples); Developer keys (Keys.tsx, loaded on
// demand: it carries the wallet adapter); Version Notes (VERSION_NOTES). Every
// statement here follows the code: README.md's API, MCP and Proofs sections,
// crates/service/src/http_v1.rs, v1.rs, mcp.rs and scripts/verify_anchor.py.
// Every page credits CoinGecko and links the Terms (CreditsAndTerms).
import { Suspense, lazy, useEffect, useRef } from 'react'
import { HAS_TOKEN, ORIGIN, TOKEN } from '../site'
import { PageHeader } from '../../components/ui'
import { REPO_URL } from '../../intro'
import { MESSAGES, type AnchorState } from '../../proofs'
import { usePoll } from '../../hooks'
import { proofsApi } from '../../api'
import { DEV_PAGES, MURMURATION_REPO, MURMURATION_SITE, OPENAPI_URL, SITE, devHref, type DevPage } from './developers'
import { C, Code, CreditsAndTerms, Facts, Out, Section } from './parts'
import { Reference } from './Reference'
import { OwnershipDocs } from './OwnershipDocs'
import { VERSION_NOTES } from './versionNotes'
import { PofCard } from './pof/PofCard'
import { useForensicsMinimum } from '../forensics/useMinimum'

const Keys = lazy(() => import('./Keys'))

const API = `${SITE}/api/v1`
const MCP = `${SITE}/mcp`

export default function Developers({ page }: { page: DevPage }) {
  const p = DEV_PAGES.find((x) => x.id === page) ?? DEV_PAGES[0]
  return (
    <div className="grid min-w-0 gap-6 lg:grid-cols-[12.5rem_minmax(0,1fr)]" data-testid="developers" data-page={p.id}>
      <PageList page={p.id} />
      <div className="flex min-w-0 flex-col gap-6">
        <Body page={p.id} />
        <CreditsAndTerms />
      </div>
    </div>
  )
}

/** The section's pages: a column on a wide screen, a sideways list on a phone. */
function PageList({ page }: { page: DevPage }) {
  const nav = useRef<HTMLElement>(null)
  useEffect(() => {
    const el = nav.current?.querySelector<HTMLElement>('[aria-current=page]')
    if (el && innerWidth < 1024) el.scrollIntoView({ block: 'nearest', inline: 'nearest' })
  }, [page])
  return (
    <nav ref={nav} aria-label="Developers pages" className="-mx-1 min-w-0 overflow-x-auto border-b border-line lg:sticky lg:top-6 lg:mx-0 lg:self-start lg:overflow-visible lg:border-0">
      <ul className="flex min-w-max gap-1 px-1 lg:min-w-0 lg:flex-col lg:gap-0.5 lg:px-0">
        {DEV_PAGES.map((x) => {
          const on = x.id === page
          return (
            <li key={x.id}>
              <a
                href={devHref(x.id)}
                aria-current={on ? 'page' : undefined}
                className={`-mb-px block border-b-2 px-3 py-2.5 text-sm whitespace-nowrap no-underline hover:no-underline lg:mb-0 lg:rounded-[3px] lg:border-b-0 lg:border-l-2 lg:py-1.5 ${on ? 'border-ink font-medium text-ink lg:bg-surface' : 'border-transparent text-muted hover:text-ink'}`}
              >
                {x.label}
              </a>
            </li>
          )
        })}
      </ul>
    </nav>
  )
}

function Body({ page }: { page: DevPage }) {
  switch (page) {
    case 'overview':
      return <Overview />
    case 'api':
      return <DataApi />
    case 'stream':
      return <Stream />
    case 'community':
      return <CommunityApi />
    case 'mcp':
      return <Mcp />
    case 'ownership':
      return <OwnershipDocs />
    case 'proofs':
      return <Proofs />
    case 'examples':
      return <Examples />
    case 'keys':
      return (
        <Suspense fallback={<p data-state="loading" className="text-sm text-muted">Loading…</p>}>
          <Keys />
        </Suspense>
      )
    case 'versions':
      return <Versions />
  }
}

// ---- Overview ----

const BLURBS: Record<Exclude<DevPage, 'overview'>, string> = {
  api: 'Pools, bars, trades, holders and the brain’s features, as JSON under /api/v1. No key needed.',
  stream: 'Trades, pool reserves and feature vectors over one WebSocket; and the brain’s own feed for bots: graduations, its verdicts seconds later, drains and alerts.',
  community: 'What this site’s own pages read: today’s graduates, coin cards, coin checks, rounds and stakers.',
  mcp: 'Four tools for AI agents such as Claude at /mcp: status, find, describe and run; the ownership map; and Wallet Forensics, currently for holders.',
  ownership: 'Who really owns a token: holders joined into entities by what Solana shows, with concentration measures. One model, ownership/1, for any system.',
  proofs: 'How a record the brain kept can be checked against Solana without trusting the brain.',
  examples: 'Murmuration, an app built on this API, and short examples in curl, JavaScript and Python.',
  keys: HAS_TOKEN ? `Sign in with a wallet that stakes ${TOKEN} to make up to three free keys. For now a key is also how holders reach Wallet Forensics in the API.` : 'Keys for your own apps.',
  versions: 'What each release of this site changed.',
}

function Overview() {
  const min = useForensicsMinimum()
  return (
    <>
      <PageHeader
        title="Developers"
        note={`Build on what the brain sees: its read API, a live stream, this site’s own reads, MCP for AI agents, and proofs anyone can check. ${HAS_TOKEN ? `Everything here is public except Wallet Forensics, which is currently for ${TOKEN} holders. A free developer key raises your rate limit and counts your use; for now it is also what opens Wallet Forensics through the API, when its wallet holds or stakes ${min}.` : 'A developer key raises an app’s rate limit and counts its use.'}`}
      />
      <Section title="At a glance">
        <Facts
          rows={[
            ['Data API', <C key="a">{API}</C>],
            ['Live stream', <C key="s">{`${API.replace(/^http/, 'ws')}/stream`}</C>],
            ['The brain’s feed (bots)', <C key="f">{`${API}/feed`}</C>],
            ['MCP', <C key="m">{MCP}</C>],
            ['Without a key', '10 requests a second for each address'],
            ['With a developer key', '50 requests a second for the key'],
            ...(HAS_TOKEN ? [['Wallet Forensics', `Currently for holders: a developer key (a key needs ${TOKEN} staked) whose wallet holds or stakes ${min}`] as [string, string]] : []),
            [
              'OpenAPI',
              <a key="o" href={OPENAPI_URL} target="_blank" rel="noreferrer">
                /developers/openapi.json
              </a>,
            ],
            ['Trading', 'Paper only: the brain never trades real money here, and nothing it says is advice.'],
          ]}
        />
      </Section>
      <ul className="grid gap-4 md:grid-cols-2" aria-label="The pages">
        {DEV_PAGES.filter((p) => p.id !== 'overview').map((p) => (
          <li key={p.id} className="flex min-w-0 flex-col gap-1 rounded-[4px] border border-line bg-card p-4">
            <a href={devHref(p.id)} className="font-medium">
              {p.label}
            </a>
            <p className="text-sm text-muted">{BLURBS[p.id as Exclude<DevPage, 'overview'>]}</p>
          </li>
        ))}
      </ul>
      <PofCard />
    </>
  )
}

// ---- Data API ----

function DataApi() {
  return (
    <>
      <PageHeader title="Data API" note="What the brain has read about Solana’s pools, served as JSON: the pools it watches, their bars and trades, holders, and the brain’s own readings of each pool every ten seconds." />
      <Section title="Reading">
        <p>
          Every read is a <C>GET</C> under <C>{API}</C> and answers JSON. No key is needed. Pools are Solana addresses, comma-separated, at most 200 in one call. Times (<C>from</C>, <C>to</C>, <C>since</C>, <C>at</C>) are UNIX seconds or RFC 3339.
        </p>
        <Code code={`curl -s '${API}/universe?tier=hot'`} label="The pools the brain watches most closely" />
        <Facts
          rows={[
            ['Bars', 'tf 1m: the last 24 hours by default, up to 7 days; 5m: 48 hours, up to 30 days; 1h: 14 days, up to 200 days. Columns t, open, high, low, close, volume_usd.'],
            ['Trades', 'The last 24 hours by default, 300 at a time, up to 1,000.'],
            ['Feature series', 'The last 2 hours by default, up to 14 days; a row every 10 seconds, or wider so one answer stays near 3,000 rows.'],
            ['Errors', <span key="e">JSON with an <C>error</C> in words: 400 for a bad input, 404 when the brain has nothing for it (features for a pool it doesn’t track), 429 over the rate limit.</span>],
          ]}
        />
      </Section>
      <Section title="Rate limits and keys">
        <Facts
          rows={[
            ['Without a key', '10 requests a second for each address.'],
            ['With a developer key', '50 requests a second for the key, and your use counted under its name.'],
            ['Over the limit', <span key="o">HTTP 429 with <C>{'{"error": "rate limit: 10 requests a second"}'}</C>. Wait a second and try again.</span>],
          ]}
        />
        <p>
          Send a key as <C>Authorization: Bearer mbd_…</C>. A key whose wallet no longer stakes enough, or one you revoked, quietly counts as no key: nothing breaks, the rate drops back. Make keys on the{' '}
          <a href={devHref('keys')}>Developer keys</a> page.
        </p>
        <p>
          Asking the brain to watch pools (<C>POST /interest</C>) and finding a token’s pool by its mint (<C>/resolve</C>) need a partner key, which the site’s operator issues to apps such as Murmuration.
        </p>
        <p>
          <C>GET</C> requests to <C>/api/v1</C> work from any website’s JavaScript (CORS allows every origin, without cookies).
        </p>
      </Section>
      <Section title="Where the data comes from">
        <p>
          Pools, prices, volumes, reserves, bars, trades and holders come from CoinGecko’s on-chain data (GeckoTerminal), read by the brain within its own credit budget; responses built from them name it in <C>source</C>. Every number traces to a stored
          response: <C>/api/evidence/&lt;hash&gt;</C> returns the exact bytes the brain received.
        </p>
      </Section>
      <Reference page="api" />
    </>
  )
}

// ---- Live stream ----

const STREAM_JS = `const pools = '<pool>,<pool>'
const ws = new WebSocket(\`${ORIGIN.replace(/^http/, 'ws')}/api/v1/stream?pools=\${pools}&kinds=trade&features=false\`)
ws.onmessage = (m) => {
  const msg = JSON.parse(m.data)
  if (msg.type === 'hello') console.log('following', msg.pools, 'features', msg.registry)
  if (msg.type === 'event') console.log(msg.pool, msg.kind, msg.event)
  if (msg.type === 'lagged') console.warn('missed', msg.missed)
}`

const FEED_CURL = `curl -sN -H "Authorization: Bearer $MB_KEY" '${SITE}/api/v1/feed?kinds=graduation,verdict'`

const FEED_JS = `// Node 18+: read the feed and resume where it left off.
let last = null
async function follow() {
  const r = await fetch('${SITE}/api/v1/feed', {
    headers: { authorization: \`Bearer \${process.env.MB_KEY}\`, ...(last ? { 'last-event-id': last } : {}) },
  })
  let buf = ''
  for await (const chunk of r.body.pipeThrough(new TextDecoderStream())) {
    buf += chunk
    let i
    while ((i = buf.indexOf('\\n\\n')) >= 0) {
      const block = buf.slice(0, i); buf = buf.slice(i + 2)
      const id = block.match(/^id: (.*)$/m)?.[1]
      const event = block.match(/^event: (.*)$/m)?.[1]
      const data = block.match(/^data: (.*)$/m)?.[1]
      if (id) last = id
      if (event === 'verdict') console.log(JSON.parse(data).words)
    }
  }
  setTimeout(follow, 3000) // the stream ended: reconnect from the last id
}
follow()`

function Stream() {
  return (
    <>
      <PageHeader title="Live stream" note="One WebSocket for the pools you follow: their trades, reserves and statistics as the brain hears them, and its feature vectors every ten seconds. Every client shares the brain’s own feeds, so nobody opens a provider connection of their own. And for bots, the brain’s own feed: each coin that graduates, its verdict seconds later, drains and alerts." />
      <Section title="Connecting">
        <p>
          Open <C>{`${API.replace(/^http/, 'ws')}/stream?pools=…`}</C>. <C>pools</C> is required: pools the brain tracks, comma-separated (the brain refuses the connection when it tracks none of them). <C>kinds</C> picks the events (default{' '}
          <C>trade,pool_reserves,pool_stats</C>), and <C>features=false</C> leaves out the feature vectors.
        </p>
        <Code code={STREAM_JS} label="In a browser or Node" />
        <p>While you’re connected, your pools count as watched: the brain’s trade stream follows them, within its budget.</p>
      </Section>
      <Section title="Messages">
        <Facts
          rows={[
            [<C key="h">hello</C>, 'First: the pools and kinds you follow, and the feature registry’s hash.'],
            [<C key="e">event</C>, <span key="e2">One event: <C>pool</C>, <C>kind</C>, the brain’s <C>event</C> (with <C>event_time</C> and <C>available_at</C> in microseconds, its <C>source</C> and <C>evidence</C>), and <C>skipped</C>, how many were left out so far.</span>],
            [<C key="l">lagged</C>, 'Your connection fell behind and missed this many events.'],
            [<C key="f">features</C>, <span key="f2">The feature vectors of your pools at a 10-second boundary, each with its <C>pool</C>.</span>],
          ]}
        />
        <p>
          A connection gets at most 20 events a second without a key or with a developer key, and 1,000 with a partner key; the rest are skipped and counted in <C>skipped</C>. A browser’s WebSocket can’t send an <C>Authorization</C> header, so keys work from a server: Murmuration holds its
          key on its server and relays the stream to browsers.
        </p>
      </Section>
      <Section title="The brain’s feed for bots">
        <p>
          <C>{`GET ${API}/feed`}</C> sends the brain’s own events as Server-Sent Events, as they happen: each coin that graduates from pump.fun to PumpSwap (<C>graduation</C>), the brain’s first checks of it seconds later (<C>verdict</C>), SOL leaving the pools it watches (
          <C>drain</C>), live alerts and graduates that failed their first checks (<C>alert</C>). Every event carries its <C>latency</C>: when it happened on Solana, when the brain heard of it, when its checks were done and when it was sent.
        </p>
        <p>
          It needs a developer key{HAS_TOKEN ? `, so it works for wallets with ${TOKEN} staked` : ''}: send it as <C>Authorization: Bearer mbd_…</C>. A browser’s EventSource can’t send that header, so connect from a server.
        </p>
        <Code code={FEED_CURL} label="Watch graduations and verdicts" />
        <Code code={FEED_JS} label="Follow it from Node, resuming where it left off" />
        <Facts
          rows={[
            [<C key="h">hello</C>, 'First: the kinds you follow and the newest event id.'],
            [<C key="v">verdict</C>, <span key="v2">The brain’s first checks: <C>pass</C>, the checks that failed, <C>words</C> (one sentence), the creator’s record and the first minute’s buyers (sometimes in a second <C>verdict</C> with <C>update: "first_minute"</C>). Facts, never advice. <C>pass</C> means no check failed; it is not a safety rating, since the coin’s creator controls every fact these checks read (the fixed <C>note</C> says so).</span>],
            ['Resuming', <span key="r">Send <C>Last-Event-ID</C> (or <C>?after=</C>) and what you missed comes first, up to 500 events a connection; past that, <C>more</C> tells you to reconnect. Events are kept 7 days (<C>gap</C> when older ones are gone).</span>],
            ['Kinds', <span key="k"><C>?kinds=graduation,verdict</C> picks them; the default is every kind.</span>],
            ['Limits', 'Live streams are shared by every stream on the site: 150 open at once in all, 3 from one address, 2 per developer key. Read promptly: a client that falls 256 events behind is let go.'],
            ['Speed', 'From a graduation on Solana to the brain’s verdict usually takes a second or two; the Brain Cam shows today’s times stage by stage.'],
          ]}
        />
      </Section>
      <Reference page="stream" title="Reference: the stream and the feed" />
    </>
  )
}

// ---- Community API ----

function CommunityApi() {
  return (
    <>
      <PageHeader title="Community API" note="The reads behind this site’s own pages: the Brain Cam, Check a coin, the Holders page, Ask the Brain’s overview and the track record. Public and read-only." />
      <Section title="What you can read">
        <Facts
          rows={[
            [<C key="1">/api/community/mind</C>, 'The Brain Cam’s feed: what the brain is doing and thinking now.'],
            [<C key="2">/api/community/mind/today</C>, 'Today’s coins: graduates from pump.fun, coins found, checks run.'],
            [<C key="3">/api/community/mind/coins/&#123;pool&#125;</C>, 'One coin’s card.'],
            [<C key="4">/api/community/check/&#123;mint&#125;</C>, <span key="4b">Check a coin: the brain’s checks on any Solana coin. Ask with <C>Accept: text/event-stream</C> to get each step as it finishes.</span>],
            [<C key="5">/api/community/rounds</C>, 'The research rounds holders voted on, and what the brain found.'],
            [<C key="6">/api/community/stakers</C>, 'Every staking wallet and its stakes.'],
            [<C key="7">/api/community/ask</C>, 'Ask the Brain’s overview: whether it’s open and today’s site-wide asks. Asking itself is for holders, signed in on this site.'],
            [<C key="8">/api/community/record</C>, 'The brain’s track record: its verdict and first check on each recent graduate (never its later re-checks) and its takes, where each is sealed on Solana, what happened next, matches and misses, with totals and the base rate beside them.'],
          ]}
        />
        <p>
          A coin check reads Solana on the brain’s own budget, so it has limits: five fresh checks per visitor every ten minutes, a daily cap for the whole site, and a result reused for ten minutes, so a repeat costs nothing.
        </p>
      </Section>
      <Section title="What isn’t for other sites">
        <p>
          Everything else under <C>/api/community</C> is this site’s own: signing in, voting, asking. Those use a cookie session and accept only this site’s pages. There is no CORS under <C>/api/community</C>, so a page on another site can’t read
          these from the browser either: call them from your server. For data in your own pages, use <a href={devHref('api')}>the Data API</a>.
        </p>
      </Section>
      <Reference page="community" />
    </>
  )
}

// ---- MCP ----

const MCP_ADD = `claude mcp add --transport http matrioshka-pump ${MCP} \\
  --header "Authorization: Bearer $MB_DEV_KEY"`
const MCP_JSON = `{
  "mcpServers": {
    "matrioshka-pump": {
      "type": "http",
      "url": "${MCP}",
      "headers": { "Authorization": "Bearer \${MB_DEV_KEY}" }
    }
  }
}`
const MCP_CURL = `curl -s ${MCP} -H 'content-type: application/json' \\
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"status","arguments":{}}}'`

function Mcp() {
  const min = useForensicsMinimum()
  return (
    <>
      <PageHeader title="MCP for agents" note="AI agents such as Claude work the brain over MCP: the same four verbs the brain’s own command line and HTTP API use, with every answer citing what the brain stored." />
      <Section title="Connecting">
        <p>
          The server is at <C>{MCP}</C>: MCP over streamable HTTP, JSON-RPC requests POSTed, one JSON answer each (no server-sent stream). Without a key an agent can read everything a visitor can; a developer key names it in the usage counts.
        </p>
        <Code code={MCP_ADD} label="Claude Code (leave the header out to connect without a key)" />
        <Code code={MCP_JSON} label="Or in a project’s .mcp.json" />
        <Code code={MCP_CURL} label="Or by hand" />
        <p>From a browser, /mcp answers only pages on this site (it checks the Origin header). It speaks MCP 2025-11-25, 2025-06-18, 2025-03-26 and 2024-11-05.</p>
      </Section>
      <Section title="The four tools">
        <Facts
          rows={[
            [<C key="s">status</C>, 'The brain at a glance: feeds, engine, CoinGecko budget, agenda counts and your own scope. Free; call it first.'],
            [<C key="f">find</C>, 'Lists objects of a kind: pools, candidates, the agenda, claims, memos, policies, proposals, templates, models, the tournament, actions, evidence, attention, anchors.'],
            [<C key="d">describe</C>, 'One object with its evidence and links: a pool, a screen, a memo, a policy, a model, a record’s proof, an action’s arguments, a stored response.'],
            [<C key="r">run</C>, <span key="r2">A named action with arguments; <C>describe kind=action id=&lt;name&gt;</C> gives its schema.</span>],
          ]}
        />
      </Section>
      <Section title="The ownership tool">
        <p>
          <C>ownership</C> gives a token’s ownership map (<C>ownership/1</C>): its holders joined into entities by what Solana shows, with concentration measures. Arguments <C>mint</C>, <C>at</C>, <C>depth</C> and <C>view</C>, as the{' '}
          <a href={devHref('ownership')}>Ownership map</a> page describes; without a key it answers as a visitor does.
        </p>
      </Section>
      <Section title="The wallets tool">
        <p>
          <C>wallets</C> is <a href="#/forensics">Wallet Forensics</a> (<C>ownership/2</C>){HAS_TOKEN ? `, currently for ${TOKEN} holders: it answers an agent token, a partner key or a developer key whose wallet holds or stakes ${min}, and without one says so` : ''}. Give <C>wallet</C> for a wallet’s role, activity, groups and links; <C>wallet</C> and <C>with</C> for whether two wallets move together or share a paper trail; <C>coin</C> for a coin’s early buyers, their swaps, the links among them and their groups; <C>life</C> with a coin’s mint for its whole life: its holders now, what links them and what stands out; <C>scan</C> (an object of filters: <C>channel</C>, <C>tier</C>, <C>family</C>, <C>min_size</C>, <C>sort</C>, <C>limit</C>, <C>offset</C>; <C>{'{}'}</C> for the defaults) for the latest run’s groups without naming a wallet, ordered by the strength of their evidence, never a judgement of the wallets; <C>group</C> with a group’s id for its members and the coins they bought early together; nothing for the method cards. Every link has its channel (a paper trail, or coordination), strength, evidence, alternative explanation and error rate. Coordination appears once validated or, when the site’s owner allows it, before, each such link marked <C>"unvalidated": true</C>. The same answers as <C>/api/v1/wallets/…</C> (a coin’s at <C>/api/v1/wallets/coins/&lt;mint&gt;</C>, its whole life at <C>/api/v1/wallets/life/&lt;mint&gt;</C>, the scanner at <C>/api/v1/wallets/scan</C>, a group at <C>/api/v1/wallets/group/&lt;id&gt;</C>); schema at <C>/api/v1/wallets/schema.json</C>.
        </p>
      </Section>
      <Section title="Scopes and what waits for the owner">
        <p>
          Each caller has a scope: <C>read</C> &lt; <C>memo</C> &lt; <C>propose</C> &lt; <C>owner</C>.
        </p>
        <Facts
          rows={[
            ['read', 'status, find, describe, and the actions that only read (checking a memo’s grounding, bars, holders, venues, staged models). Anyone, and every developer key.'],
            ['memo', 'Also claims agenda items, writes memos and claims (each number citing stored evidence), and asks for screens and replays.'],
            ['propose', 'Also proposes paper policies, imports models and enters them in the paper tournament, and asks for the actions below.'],
            ['owner', 'Everything, including keys, settings and deciding approvals.'],
          ]}
        />
        <p>
          On this site developer keys have the read scope. Keys that write are made by the site’s operator. Four actions never happen on an agent’s word alone: loading a live policy, promoting a model, turning the kill switch off, and changing the
          mandate. An agent that asks gets <C>awaiting_approval</C> and an id; nothing happens until the owner approves, and the brain checks the request again then. This site trades on paper only.
        </p>
      </Section>
    </>
  )
}

// ---- Proofs ----

const VERIFY_PY = `curl -sO https://raw.githubusercontent.com/metavert-io/matrioshka-brain/main/scripts/verify_anchor.py
python3 verify_anchor.py policy:<hash> --brain ${SITE}`

function anchorWords(s: AnchorState | null | undefined, batches: number, network: string): string {
  if (!s) return 'Reading this site’s anchoring…'
  switch (s.state) {
    case 'off':
      return 'Anchoring is off on this site right now, so there are no proofs to check here yet. The steps below are how to check one wherever a brain anchors its records.'
    case 'paused':
      return `Anchoring is paused on this site (${batches} ${batches === 1 ? 'batch' : 'batches'} so far). Records already anchored can still be checked.`
    case 'failing':
      return `This site’s anchoring can’t reach its signer just now (${batches} ${batches === 1 ? 'batch' : 'batches'} so far). Records already anchored can still be checked.`
    default:
      return batches ? `Anchoring is on: this site has committed ${batches} ${batches === 1 ? 'batch' : 'batches'} recently, on Solana ${network}.` : `Anchoring is on, on Solana ${network}; the first batch hasn’t landed yet.`
  }
}

function Proofs() {
  const a = usePoll(() => proofsApi.anchors(5), 60_000)
  const state = a.data?.state
  return (
    <>
      <PageHeader title="Verifying proofs" note="Every record the brain keeps can be committed to Solana, so anyone can check that it existed, unchanged, before its outcome was known, without trusting the brain." />
      <p data-testid="dev-anchoring" data-state={a.error ? 'error' : state?.state ?? 'loading'} className="rounded-[3px] border-l-2 bg-surface px-3 py-2 text-sm" style={{ borderColor: state?.state === 'running' || state?.state === 'waiting' ? 'var(--st-good)' : 'var(--st-warning)' }}>
        {a.error ? 'Can’t read this site’s anchoring just now; the steps below still hold.' : anchorWords(state, a.data?.batches.length ?? 0, a.data?.network ?? 'mainnet')}
      </p>
      <Section title="What is anchored">
        <p>
          Each decision the engine journals, each policy version, model, research memo and proposal, and on this site each verdict, check and shown take on a graduate, goes into a Merkle tree every few minutes, and the tree’s root goes on Solana in one
          Memo transaction, signed by a key that does nothing else. A record
          is named by its kind: a journal number such as <C>1234</C>, or <C>policy:&lt;hash&gt;</C>, <C>model:&lt;hash&gt;</C>, <C>memo:&lt;id&gt;</C>, <C>proposal:&lt;id&gt;</C>. The brain’s checks of graduates carry no coin creator’s
          address: the chain itself links each coin to its creator. Memos and proposals are anchored exactly as their authors wrote them.
        </p>
      </Section>
      <Section title="Three ways to check">
        <Facts
          rows={[
            [
              'In the browser',
              <span key="b">
                The <a href="#/proofs">Proofs</a> page looks a record up and checks it against Solana’s public RPC on your click, showing the chain’s own slot and time.
              </span>,
            ],
            [
              'With Python',
              <span key="p">
                <Out href={`${REPO_URL}/blob/main/scripts/verify_anchor.py`}>verify_anchor.py</Out> needs only Python’s standard library. It uses the public RPC of the proof’s network unless you give <C>--rpc</C>; <C>--anchor-key</C> pins a key
                you trust; <C>--json</C> prints one JSON object. It exits 0 only when the record is verified (1 not verified, 2 when the proof or the transaction can’t be read).
              </span>,
            ],
            [
              'Raw',
              <span key="r">
                <C>GET /api/proofs/&lt;record&gt;</C> returns the proof (<C>mb-proof-view/1</C>), and <C>GET /api/anchors</C> the recent batches and the anchor key. <C>GET /api/anchors/&lt;batch&gt;/leaves</C> returns every record in a
                batch, page by page (<C>mb-anchor-leaves/1</C>: the exact bytes hashed and each one’s path to the root), so the whole root can be rebuilt. The brain’s own command line has <C>mb verify &lt;record&gt;</C>.
              </span>,
            ],
          ]}
        />
        <Code code={VERIFY_PY} label="Check a record from any computer" />
      </Section>
      <Section title="What is checked">
        <p>
          Offline: the record’s bytes hash to its leaf, the path leads from the leaf to the root, and the memo names that root, batch and count. On chain: the batch’s transaction succeeded, was signed by the anchor key, carries the memo, and landed at
          the slot (and time) the proof says. The anchor key is the one the brain gave unless you pin your own; compare it with the one <C>/api/anchors</C> publishes.
        </p>
        <p className="text-xs text-muted">When a record isn’t verified, the reason is one of these:</p>
        <ul className="flex flex-col gap-1 text-sm" aria-label="Reasons a record isn’t verified">
          {(Object.entries(MESSAGES) as [string, string][]).map(([code, m]) => (
            <li key={code} className="flex flex-wrap gap-x-2">
              <C>{code}</C>
              <span>{m}</span>
            </li>
          ))}
          <li className="flex flex-wrap gap-x-2">
            <C>changed</C>
            <span>the proof holds for what was committed, but the database’s copy of the record has changed since</span>
          </li>
        </ul>
      </Section>
    </>
  )
}

// ---- Examples ----

const MURM_ROUTES: [string, string][] = [
  ['GET /universe', 'Who is in the flock: the brain’s hot and warm pools, with token details and 24-hour statistics'],
  ['GET /bars?pools=…&tf=1h', 'Fourteen days of hourly prices: correlation, its eigenmodes, the layout, phases'],
  ['GET /bars?pools=…&tf=5m', 'Forty-eight hours of five-minute prices: who turns first, and each token’s attractor'],
  ['GET /trades?pools=…', 'The latest 300 trades per pool, with their wallets: the currents between tokens'],
  ['GET /holders?pools=…', 'Holder counts, top holders, holder history and top traders: gravity wells'],
  ['GET /pools/{pool}/features?at=', 'The brain’s readings for a token, now or at the replay’s hour'],
  ['GET /api/evidence/{hash}', 'The exact provider response behind a trade'],
  ['GET /resolve, POST /interest', 'Finding a pool for a token in a visitor’s wallet, and asking the brain to watch it (partner key)'],
  ['GET /stream', 'Live trades for the busiest pools, relayed to browsers by its server'],
]

const EX_CURL = `curl -s '${API}/pools/<pool>/bars?tf=5m'`
const EX_JS = `const BASE = '${API}'
const { pools } = await (await fetch(\`\${BASE}/universe?tier=hot\`)).json()
const pool = pools[0].address
const { columns, bars } = await (await fetch(\`\${BASE}/pools/\${pool}/bars?tf=5m\`)).json()
console.log(columns, bars[pool]?.slice(-3)) // t, open, high, low, close, volume_usd`
const EX_PY = `import json, os, urllib.request

req = urllib.request.Request(
    "${API}/trades?pools=<pool>&limit=50",
    headers={"Authorization": f"Bearer {os.environ['MB_DEV_KEY']}"},  # optional: the higher rate
)
with urllib.request.urlopen(req) as r:
    print(json.load(r)["trades"])`

function Examples() {
  return (
    <>
      <PageHeader title="Example code" note="An app built on this API, and a few lines to start your own." />
      <Section
        title="Murmuration"
        note="Solana’s long tail as a living 3D murmuration: where each token flies comes from how its price moves with every other token’s, and live trades fly off as sparks."
        aside={
          <p className="flex flex-wrap gap-x-4 gap-y-1 text-sm">
            <Out href={MURMURATION_SITE}>See it live</Out>
            <Out href={MURMURATION_REPO}>Source on GitHub</Out>
          </p>
        }
      >
        <p>
          Murmuration gathers nothing itself and keeps no database: every price, trade, wallet and holder it shows comes from a Matrioshka brain’s <C>/api/v1</C>, the same API this site serves. A harvest takes about a dozen requests and rebuilds
          the sky every 15 minutes. It holds a partner key on its server, never sends it to the browser, and credits CoinGecko wherever its data shows.
        </p>
        <div className="min-w-0 overflow-x-auto">
          <table className="w-full text-sm">
            <caption className="pb-1 text-left text-xs text-muted">What it reads</caption>
            <thead className="text-left text-xs text-muted">
              <tr>
                <th className="py-1 pr-3 font-medium">Route</th>
                <th className="py-1 font-medium">For</th>
              </tr>
            </thead>
            <tbody>
              {MURM_ROUTES.map(([r, f]) => (
                <tr key={r} className="border-t border-line align-top">
                  <td className="w-[42%] py-1.5 pr-3 font-mono text-xs break-all sm:w-auto sm:break-normal sm:whitespace-nowrap">{r}</td>
                  <td className="py-1.5 text-sm">{f}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </Section>
      <Section title="Start here">
        <Code code={EX_CURL} label="A pool’s five-minute bars (curl)" />
        <Code code={EX_JS} label="The hottest pool’s latest bars (JavaScript)" />
        <Code code={EX_PY} label="Recent trades with a key (Python, standard library)" />
        <p>
          The live stream has <a href={devHref('stream')}>its own example</a>, and agents connect over <a href={devHref('mcp')}>MCP</a>.
        </p>
      </Section>
    </>
  )
}

// ---- Version Notes ----

const DAY = new Intl.DateTimeFormat('en-US', { month: 'long', day: 'numeric', year: 'numeric', timeZone: 'UTC' })

function Versions() {
  return (
    <>
      <PageHeader title="Version Notes" note="What each release of this site changed, newest first. Dates are when it went live, Eastern time." />
      <ol className="flex flex-col gap-4" aria-label="Releases">
        {VERSION_NOTES.map((v) => (
          <li key={`${v.date}-${v.title}`} data-version={v.date}>
            <Section title={v.title} note={<time dateTime={v.date}>{DAY.format(Date.parse(`${v.date}T12:00:00Z`))}</time>}>
              <ul className="flex list-disc flex-col gap-1.5 pl-5">
                {v.notes.map((n) => (
                  <li key={n}>{n}</li>
                ))}
              </ul>
              {v.prs.length > 0 && <p className="text-xs text-muted">Pull requests {v.prs.map((n) => `#${n}`).join(', ')}</p>}
            </Section>
          </li>
        ))}
      </ol>
    </>
  )
}

