// The Roadmap tab's words: what holders can do now, what's being built, and
// what waits on data, in plain words for Pump.fun traders. The Founder
// Badge's line counts what's left from the badge's own info.
import type { BadgeInfo } from './badge.ts'
import { TOKEN, tokensFull, type CommunityOn } from './community.ts'
import { tiers } from './holders.ts'
import { HAS_BADGE } from './site.ts'
import type { TabId } from './tabs.ts'

export type RoadmapItem = {
  id: string
  title: string
  text: string
  points?: string[]
  /** A Holders tab that has it now. */
  tab?: TabId
  /** A page elsewhere on the site that has it now. */
  link?: { href: string; label: string }
}

export type RoadmapStage = { id: 'live' | 'building' | 'data'; title: string; tag: string; items: RoadmapItem[] }

export const ROADMAP_INTRO = 'Matrioshka-brain is an AI that watches Pump.fun and PumpSwap coins all day and writes up what it finds. Holders vote on what it digs into next.'

export const ROADMAP_FOOT = 'Plans can change. Nothing here pays holders, and nothing here is advice.'

/** The Founder Badge's line: how many are left, when the brain says. */
export function badgeLine(b: BadgeInfo | null | undefined): string {
  const base = 'A brain badge for early holders.'
  if (!b?.enabled || typeof b.supply !== 'number') return `${base} Only a limited number will ever exist.`
  if (b.claimed >= b.supply) return `${base} All ${tokensFull(b.supply)} have been claimed.`
  return `${base} Only ${tokensFull(b.supply)} will ever exist: ${tokensFull(b.supply - b.claimed)} left.`
}

export function roadmap(c: Pick<CommunityOn, 'pools' | 'settings'>, badge: BadgeInfo | null | undefined, hasBadge: boolean = HAS_BADGE): RoadmapStage[] {
  const t = tiers(c)
  const h = c.settings.round_hours
  return [
    {
      id: 'live',
      title: 'Live now',
      tag: 'Live',
      items: [
        {
          id: 'brain-cam',
          title: 'Brain Cam: watch it think',
          text: 'A live window into what the brain is doing right now.',
          points: [
            'The coins it’s watching, and how many it checked today.',
            'Every coin it passes on, and why, in plain words: “the dev can still mint more”, “the top 10 wallets hold over half”, “the liquidity can be pulled”.',
            'What it’s researching for holders, and its write-up taking shape.',
            'Its fast side’s calls on paper (no real trades), shown 30 minutes late: when it would have stepped in, and when it stood aside.',
            'A fuel gauge: how much market data it can still afford today.',
            'A full-screen mode for streams.',
          ],
          link: { href: '#/braincam', label: 'Open the Brain Cam →' },
        },
        { id: 'vote', title: 'Vote', text: `Stake, then vote on what the brain looks into next. A new round every ${h === 1 ? 'hour' : `${h} hours`}.`, tab: 'vote' },
        { id: 'stake', title: 'Stake', text: `Lock ${TOKEN} in a ${t.days} pool. Longer locks count more in the vote: ${t.weights}.`, tab: 'stake' },
        { id: 'stakers', title: 'Stakers', text: 'See every wallet that’s staking and how much of the vote each one has.', tab: 'stakers' },
        ...(hasBadge ? [{ id: 'badge', title: 'Founder Badge', text: badgeLine(badge), tab: 'badge' as const }] : []),
      ],
    },
    {
      id: 'building',
      title: 'Building now',
      tag: 'Building',
      items: [
        { id: 'graduation', title: 'Graduation Watch', text: 'Every day: which Pump.fun coins graduated to PumpSwap, and which ones kept their liquidity afterwards.' },
        {
          id: 'answerable',
          title: 'No more “not enough data”',
          text: 'Before a question goes to a vote, the brain checks it has the data to answer it. If it doesn’t, it starts collecting and shows a countdown, so no round is wasted.',
        },
        { id: 'call-it', title: 'Call it', text: 'Guess the answer before the brain finishes. A scoreboard shows who called it. Bragging rights only: no prizes.' },
        { id: 'share', title: 'Share cards', text: 'Ready-made images of your vote, each round’s winner and the write-up’s headline, for X and Telegram.' },
        { id: 'alerts', title: 'Telegram and X alerts', text: 'A ping when a round opens, when an hour is left, who won, and when the write-up is out.' },
        { id: 'profile', title: 'Your holder page', text: `Your wallet’s own page: ${hasBadge ? 'your Founder Badge, ' : ''}your votes, your questions and which ones won.` },
        { id: 'treasury', title: 'Open treasury', text: `What the site’s treasury holds, ${hasBadge ? 'what came in from badges, ' : ''}and what the site costs to run.` },
      ],
    },
    {
      id: 'data',
      title: 'Waiting on data',
      tag: 'Collecting data',
      items: [
        {
          id: 'holders-liquidity',
          title: 'More holders, longer liquidity?',
          text: 'Holders voted to ask whether coins with more holders keep their liquidity longer. The brain didn’t have the history to answer yet, so it will record the liquidity of every PumpSwap pool it tracks every 15 minutes, and holder counts every day. In about two weeks the question comes back to the vote, answerable this time.',
        },
      ],
    },
  ]
}
