// The Roadmap tab: what holders can do now, what's being built and what
// waits on data (words in roadmap.ts), with a link to copy for sharing.
import { useState } from 'react'
import { TOKEN } from './site'
import type { BadgeInfo } from './badge'
import type { CommunityOn } from './community'
import { ROADMAP_FOOT, ROADMAP_INTRO, roadmap } from './roadmap'
import { tabHref } from './tabs'
import { Card, Tag, plain } from './ui'

function CopyLink() {
  const [done, setDone] = useState(false)
  const url = `${location.origin}${location.pathname}${tabHref('roadmap')}`
  return (
    <button
      type="button"
      className={plain}
      onClick={() =>
        void navigator.clipboard?.writeText(url).then(
          () => {
            setDone(true)
            setTimeout(() => setDone(false), 2000)
          },
          () => setDone(false),
        )
      }
      data-k="roadmap-copy"
    >
      {done ? 'Link copied' : 'Copy link'}
    </button>
  )
}

export function RoadmapPanel({ c, badge }: { c: CommunityOn; badge: BadgeInfo | null | undefined }) {
  const stages = roadmap(c, badge)
  return (
    <Card title="Roadmap" note={`What’s live and what’s coming for ${TOKEN} holders.`} aside={<CopyLink />}>
      <p className="max-w-[68ch] text-base" data-k="roadmap-intro">
        {ROADMAP_INTRO}
      </p>
      {stages.map((stage) => (
        <section key={stage.id} aria-label={stage.title} className="flex flex-col gap-3 border-t border-line pt-4" data-stage={stage.id}>
          <h3 className="flex items-baseline gap-2 text-sm font-medium">
            {stage.title}
            <span className="num text-xs font-normal text-muted">{stage.items.length}</span>
          </h3>
          <ul className="grid gap-3 sm:grid-cols-2">
            {stage.items.map((it) => (
              <li key={it.id} className={`flex min-w-0 flex-col gap-2 rounded-[4px] p-4 ${it.points ? 'border-2 border-ink sm:col-span-2' : 'border border-line'}`} data-item={it.id}>
                <div className="flex items-start justify-between gap-3">
                  <span className={it.points ? 'text-lg font-semibold' : 'font-medium'}>{it.title}</span>
                  <Tag strong={stage.id === 'live'}>{stage.tag}</Tag>
                </div>
                <p className={`text-sm ${it.points ? '' : 'text-muted'}`}>{it.text}</p>
                {it.points && (
                  <ul className="flex list-disc flex-col gap-1.5 pl-5 text-sm text-muted">
                    {it.points.map((p) => (
                      <li key={p}>{p}</li>
                    ))}
                  </ul>
                )}
                {it.tab && (
                  <a href={tabHref(it.tab)} className="mt-auto self-start text-sm">
                    Open {it.title} →
                  </a>
                )}
                {it.link && (
                  <a href={it.link.href} className="mt-auto self-start text-sm">
                    {it.link.label}
                  </a>
                )}
              </li>
            ))}
          </ul>
        </section>
      ))}
      <p className="text-xs text-muted" data-k="roadmap-foot">
        {ROADMAP_FOOT}
      </p>
    </Card>
  )
}
