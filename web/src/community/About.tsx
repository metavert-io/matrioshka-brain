// The About tab: the holder preview films, how it works and what holders can
// do, the contract address, the rules and the disclosures
// (#/holders/about/disclosures scrolls to them).
import type { CommunityOn, Me } from './community'
import { ContractAddress } from './HoldersTop'
import { NOTHING_PAYS, holderCan, howItWorks } from './holders'
import { DisclosuresPanel, RulesPanel, VisionPanel } from './Info'

export function AboutPanel({ c, me }: { c: CommunityOn; me: Me | null | undefined }) {
  return (
    <>
      <VisionPanel c={c} me={me} />
      <section aria-label="How it works" className="flex min-w-0 flex-col gap-5 rounded-[4px] border border-line bg-card p-5" data-section="how">
        <div className="flex flex-col gap-3">
          <h2 className="text-base font-medium">How it works</h2>
          <ol className="grid gap-4 sm:grid-cols-3" data-k="how">
            {howItWorks(c).map((x, i) => (
              <li key={x.step} className="flex min-w-0 flex-col gap-1.5">
                <span className="flex items-center gap-2">
                  <span className="num flex h-6 w-6 shrink-0 items-center justify-center rounded-full bg-surface text-xs font-medium">{i + 1}</span>
                  <span className="font-medium" data-k="step">
                    {x.step}
                  </span>
                </span>
                <span className="text-sm text-muted">{x.text}</span>
              </li>
            ))}
          </ol>
        </div>
        <div className="flex flex-col gap-3 border-t border-line pt-4">
          <h3 className="text-sm font-medium">What holders can do</h3>
          <ul className="grid gap-x-6 gap-y-2 text-sm sm:grid-cols-2 lg:grid-cols-3" data-k="holders-can">
            {holderCan(c).map((x) => (
              <li key={x.k}>
                <span className="font-medium">{x.k}</span> <span className="text-muted">{x.text}</span>
              </li>
            ))}
          </ul>
          <p className="text-sm" data-k="nothing-pays">
            {NOTHING_PAYS}
          </p>
        </div>
        <ContractAddress c={c} />
      </section>
      <div className="grid items-start gap-6 lg:grid-cols-2">
        <div data-section="rules" className="scroll-mt-4">
          <RulesPanel c={c} />
        </div>
        <div data-section="disclosures" className="scroll-mt-4">
          <DisclosuresPanel c={c} />
        </div>
      </div>
    </>
  )
}
