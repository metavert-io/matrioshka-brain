// Holders (#/holders, alias #/community; the landing view when the brain has
// community voting on): holders stake MATRIOSHKA on Streamflow and vote on
// what the brain researches next. The page is in tabs, each with its own
// address (#/holders/<tab>, tabs.ts): Vote (the round, its candidates, the
// question box and, signed in, the holder's weight), Stake, Stakers (every
// staking wallet), Founder Badge, Results (past rounds and their memos) and
// About (the preview films, how it works, the contract address, the rules and
// the disclosures). Signed out, the Vote tab opens with the landing and the
// other tabs with a one-line sign-in. Panels live in src/community/; this
// file lays them out.
import { Notice, PageHeader } from '../components/ui'
import { cantLoad } from '../states'
import { WalletShell } from '../wallet'
import { AboutPanel } from '../community/About'
import { RoadmapPanel } from '../community/RoadmapTab'
import { communityApi } from '../community/api'
import { BadgePanel } from '../community/BadgeTab'
import { myFounder } from '../community/badge'
import { TOKEN, publicRpc, short, type CommunityOn } from '../community/community'
import { useHolderChain, useHolderWallet, useLoad, useSession, type Session } from '../community/hooks'
import { PastRounds } from '../community/Info'
import { Landing, SignInStrip } from '../community/HoldersTop'
import { AskPanel, CandidatesPanel, RoundPanel } from '../community/Round'
import { StakePanel } from '../community/Stake'
import { StakersPanel } from '../community/StakersTab'
import { HolderTabs } from '../community/TabBar'
import { tabHref, useHolderTab } from '../community/tabs'
import { YouPanel } from '../community/You'
import { Card, NetworkChip } from '../community/ui'

const NOTE = `Holders who stake ${TOKEN} vote on what the brain researches next. A round runs for a few hours; the question with the most staked weight is researched, and its memo is published here. Nothing here pays anyone, and the brain never trades.`

export function Community() {
  const c = useLoad(communityApi.overview, 15_000)
  if (!c.data)
    return (
      <>
        <PageHeader title="Holders" note={NOTE} />
        {c.error ? (
          <section className="rounded-[4px] border border-line bg-card px-5 py-2">
            <Notice state="error">{cantLoad('the holders page', c.error)}</Notice>
          </section>
        ) : (
          <div data-state="loading" aria-label="Loading" className="grid gap-6 lg:grid-cols-[minmax(0,1.55fr)_minmax(0,1fr)]">
            <div className="h-80 rounded-[4px] bg-surface" />
            <div className="h-80 rounded-[4px] bg-surface" />
          </div>
        )}
      </>
    )
  if (!c.data.enabled)
    return (
      <>
        <PageHeader title="Holders" note={NOTE} />
        <Card title="Community voting is off">
          <Notice state="empty">This brain doesn't run community voting. It turns on when the owner sets the token it counts (MB_COMMUNITY_MINT).</Notice>
        </Card>
      </>
    )
  return (
    <WalletShell endpoint={publicRpc(c.data.network)} autoConnect>
      <Body c={c.data} reload={c.reload} />
    </WalletShell>
  )
}

function Body({ c, reload }: { c: CommunityOn; reload: () => Promise<void> }) {
  const { tab } = useHolderTab()
  const w = useHolderWallet()
  const s = useSession(w)
  const holder = useHolderChain(c, w.address)
  const rounds = useLoad(() => communityApi.rounds(12), 60_000)
  const badge = useLoad(communityApi.badge, 60_000)
  const refresh = async () => {
    await Promise.all([reload(), s.reload()])
  }
  const founder = badge.data?.enabled && s.me ? (myFounder(badge.data, s.me.wallet)?.n ?? null) : null
  const header = (
    <PageHeader title="Holders">
      <NetworkChip network={c.network} />
      {s.me && <SessionChip s={s} alert={tab !== 'vote'} />}
    </PageHeader>
  )
  if (s.me === undefined && !s.error)
    return (
      <>
        {header}
        <div data-state="loading" aria-label="Checking your session" className="h-72 rounded-[4px] bg-surface" />
      </>
    )
  const notice = c.notice && (
    <p className="max-w-[90ch] border-l-2 border-accent pl-3 text-sm" data-k="notice">
      {c.notice}
    </p>
  )
  const signedOut = !s.me
  return (
    <>
      {header}
      {signedOut && tab === 'vote' && <Landing c={c} w={w} s={s} />}
      <HolderTabs c={c} active={tab} founder={founder} />
      {signedOut && tab !== 'vote' && tab !== 'about' && tab !== 'roadmap' && <SignInStrip w={w} s={s} />}
      <div className="flex flex-col gap-6" data-tabpanel={tab}>
        {tab === 'vote' && (
          <>
            {notice}
            {signedOut ? (
              <div className="grid items-start gap-6 lg:grid-cols-[minmax(0,1fr)_minmax(0,1.55fr)]">
                <RoundPanel c={c} />
                <CandidatesPanel c={c} me={s.me} onVoted={refresh} />
              </div>
            ) : (
              <>
                <div className="grid gap-6 lg:grid-cols-[minmax(0,1.55fr)_minmax(0,1fr)]">
                  <RoundPanel c={c} />
                  <YouPanel c={c} w={w} s={s} />
                </div>
                <div className="grid items-start gap-6 lg:grid-cols-[minmax(0,1.55fr)_minmax(0,1fr)]">
                  <CandidatesPanel c={c} me={s.me} onVoted={refresh} />
                  <AskPanel c={c} me={s.me} onAsked={reload} />
                </div>
              </>
            )}
          </>
        )}
        {tab === 'stake' && (
          <>
            <StakePanel c={c} w={w} me={s.me} holder={holder} onChanged={refresh} />
            <p className="text-sm text-muted" data-k="stake-links">
              Read the <a href={tabHref('about', 'disclosures')}>disclosures</a> before you stake. <a href={tabHref('stakers')}>Stakers</a> lists every wallet staking and its share of the vote.
            </p>
          </>
        )}
        {tab === 'stakers' && <StakersPanel c={c} mine={s.me?.wallet ?? null} />}
        {tab === 'badge' && (
          <BadgePanel
            c={c}
            w={w}
            me={s.me}
            info={{ data: badge.data ?? null, error: badge.error }}
            reload={async () => {
              await Promise.all([badge.reload(), s.reload()])
            }}
          />
        )}
        {tab === 'results' && <PastRounds c={c} rounds={rounds.data} error={rounds.error} />}
        {tab === 'roadmap' && <RoadmapPanel c={c} badge={badge.data} />}
        {tab === 'about' && <AboutPanel c={c} me={s.me} />}
      </div>
    </>
  )
}

/** Signed in, in the header on every tab: who, and a way to sign out (and why it failed, where the You panel, which
 * says so itself, isn't shown). */
function SessionChip({ s, alert }: { s: Session; alert: boolean }) {
  if (!s.me) return null
  return (
    <span className="flex items-center gap-2 text-sm" data-k="session-chip">
      <span className="text-muted">
        Signed in as <span className="num font-mono text-ink">{short(s.me.wallet)}</span>
      </span>
      <button type="button" className="text-muted underline-offset-2 hover:text-ink hover:underline" onClick={() => void s.signOut()}>
        Sign out
      </button>
      {alert && s.problem && (
        <span role="alert" style={{ color: 'var(--st-critical)' }}>
          {s.problem}
        </span>
      )}
    </span>
  )
}
