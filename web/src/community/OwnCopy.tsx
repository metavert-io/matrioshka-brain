// What only someone's own copy of the brain shows (site.ts: no community
// token): the keys it starts without, and what a page for holders says here.
import { Card } from './ui'
import { Notice, PageHeader } from '../components/ui'
import { SITE, ownerTokenHere } from './site'

/** The keys that aren't set, with what each turns on. Shown to the copy's owner only (the brain tells no one else). */
export function MissingKeys() {
  if (!SITE.missing.length) return null
  return (
    <section aria-label="Keys to add" data-testid="missing-keys" className="flex flex-col gap-2 rounded-[4px] border border-line bg-surface p-4 text-sm">
      <p className="font-medium">Your brain is running. Add a key to turn on more:</p>
      <ul className="flex flex-col gap-1.5">
        {SITE.missing.map((m) => (
          <li key={m.key} data-key={m.key}>
            <code className="font-mono text-xs">{m.key}</code> <span className="text-muted">{m.what}</span>
          </li>
        ))}
      </ul>
      <p className="text-xs text-muted">
        Keys go in the <code className="font-mono">.env</code> file next to <code className="font-mono">docker-compose.yml</code>; then start it again.
      </p>
    </section>
  )
}

/** The header's place for the wallet on an own copy: nothing where it is open, else the way in for its owner. */
export function OwnerChip() {
  if (SITE.open) return null
  return (
    <a href="#/live" data-testid="owner-chip" className="rounded-full border border-line px-3 py-1 whitespace-nowrap text-ink no-underline hover:bg-surface">
      {ownerTokenHere() ? 'Owner' : 'Owner sign-in'}
    </a>
  )
}

/** #/holders on a copy with no token. */
export function NoHolders() {
  return (
    <>
      <PageHeader title="Holders" />
      <Card title="No community token here">
        <Notice state="empty">This copy of the brain runs without a token, so there is nothing to stake or vote on, and everything else is open. A community sets its own token with MB_COMMUNITY_MINT.</Notice>
      </Card>
    </>
  )
}

/** Where a wallet would sign in: this copy has no wallet sign-in. */
export function OwnerOnly({ k }: { k?: string }) {
  return (
    <p className="text-sm" data-k={k} data-testid="owner-only">
      The owner can use it on the computer it runs on, or by entering the owner’s token on the <a href="#/live">Live page</a>.
    </p>
  )
}
