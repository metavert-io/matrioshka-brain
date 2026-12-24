// The signed-in holder: this round's weight and the next one's, what they
// hold and stake, their vote, sign out. (Signed out, the landing takes its
// place: HoldersTop.tsx.)
import { Badge, Notice } from '../components/ui'
import { TOKEN, short, tokensFull, tokensShort, voteGate, type CommunityOn } from './community'
import { ConnectWallet } from './Connect'
import type { HolderWallet, Session } from './hooks'
import { Card, plain } from './ui'

export function YouPanel({ c, w, s }: { c: CommunityOn; w: HolderWallet; s: Session }) {
  const me = s.me
  if (!me) return null
  const vote = me?.vote ? c.candidates.find((x) => x.id === me.vote!.candidate_id) : null
  const otherWallet = me && w.address && me.wallet !== w.address
  return (
    <Card
      title="You"
      label="Your wallet"
      aside={
        w.address ? (
          <button type="button" className={`${plain} text-xs`} onClick={w.disconnect}>
            Disconnect {w.name}
          </button>
        ) : undefined
      }
    >
      <div className="flex flex-col gap-4" data-k="signed-in">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <Badge health="good" label={`Signed in as ${short(me.wallet)}`} />
          <button type="button" className="text-sm text-muted underline-offset-2 hover:text-ink hover:underline" onClick={() => void s.signOut()}>
            Sign out
          </button>
        </div>
        <div className="grid grid-cols-2 gap-3">
          <div className="flex flex-col gap-1 rounded-[4px] bg-surface p-3" data-k="weight-this">
            <span className="text-xs text-muted">Your weight this round</span>
            <span className="text-3xl font-semibold tracking-tight">{tokensShort(me.weight_this_round)}</span>
          </div>
          <div className="flex flex-col gap-1 rounded-[4px] bg-surface p-3" data-k="weight-next">
            <span className="text-xs text-muted">Next round</span>
            <span className="text-3xl font-semibold tracking-tight">{tokensShort(me.weight_next_round)}</span>
          </div>
        </div>
        <p className="text-xs text-muted">
          {me.weight_next_round !== me.weight_this_round
            ? me.weight_next_round > me.weight_this_round
              ? 'A stake made since this round opened counts from the next one.'
              : 'A stake whose countdown has started stops counting from the next round.'
            : 'Weight is each stake times its pool’s weight, from the snapshot at each round’s start.'}
        </p>
        <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1.5 text-sm">
          <dt className="text-muted">In your wallet</dt>
          <dd className="num text-right font-medium" data-k="holding">
            {me.holding == null ? 'unavailable' : `${tokensFull(me.holding)} ${TOKEN}`}
          </dd>
          <dt className="text-muted">Staked</dt>
          <dd className="num text-right font-medium" data-k="staked">
            {tokensFull(me.stakes.reduce((a, x) => a + x.amount, 0))} {TOKEN}
          </dd>
          <dt className="text-muted">Your vote</dt>
          <dd className="min-w-0 text-right" data-k="vote">
            {vote ? <span className="font-medium">{vote.title}</span> : <span className="text-muted">{voteGate(me, c).ok ? 'Not yet: pick a candidate below' : 'None this round'}</span>}
          </dd>
        </dl>
        {me.problem && <Notice state="error">{me.problem}</Notice>}
        {me.excluded?.words && (
          <p className="text-sm" data-k="excluded">
            <Badge health="warning" label={me.excluded.words} />
          </p>
        )}
        {otherWallet && (
          <p className="text-sm" data-k="other-wallet">
            <Badge health="warning" label={`Your wallet is ${short(w.address!)}, but you're signed in as ${short(me.wallet)}. Sign out and in again to vote with this wallet.`} />
          </p>
        )}
        {!w.address && <p className="text-xs text-muted">Connect the same wallet to stake or unstake.</p>}
        {!w.address && <ConnectWallet w={w} />}
      </div>
      {(s.problem || w.error) && (
        <p role="alert">
          <Badge health="critical" label={(s.problem ?? w.error)!} />
        </p>
      )}
    </Card>
  )
}
