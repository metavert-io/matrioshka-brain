// Narrative tags as every surface draws them (item 23): small, quiet chips,
// a dot in the big narrative's colour, the label, a hairline border tinted
// with it. Tapping one opens the narrative's page (#/narratives/<slug>);
// clicks stop there, so a chip inside a clickable row or caption opens only
// the narrative. `HudTags` is the same on the Brain Cam's dark frame, sized
// with it (no links in the broadcast, which has no pointer).
import type { CSSProperties, MouseEvent } from 'react'
import { tagHref, tagRefsOf, type TagRef } from './tags'
import { chipStyle } from './narratives'

const stop = (e: MouseEvent) => e.stopPropagation()

/** The tags of an item (anything: read defensively, at most two). */
export function Tags({ tags, className = '', label = true, link = true }: { tags: unknown; className?: string; label?: boolean; link?: boolean }) {
  const list: TagRef[] = tagRefsOf(tags)
  if (!list.length) return null
  return (
    <span data-testid="tags" className={`inline-flex flex-wrap items-center gap-1 align-middle ${className}`} aria-label={label ? `Narrative: ${list.map((t) => t.label).join(', ')}` : undefined}>
      {list.map((t) => (
        <Chip key={t.slug} t={t} link={link} />
      ))}
    </span>
  )
}

/** One tag. */
export function Chip({ t, title, link = true }: { t: TagRef; title?: string; link?: boolean }) {
  const c = chipStyle(t.color)
  const cls = 'inline-flex max-w-[12rem] items-center gap-1 rounded-full border px-1.5 text-[11px] leading-[1.15rem] font-medium whitespace-nowrap text-ink no-underline'
  const inner = (
    <>
      <span aria-hidden="true" className="inline-block size-1.5 shrink-0 rounded-full" style={{ background: c.dot }} />
      <span className="truncate">{t.label}</span>
    </>
  )
  if (!link)
    return (
      <span data-tag={t.slug} data-parent={t.parent ?? ''} className={cls} style={{ borderColor: c.border, background: c.wash, color: 'var(--color-ink)' }}>
        {inner}
      </span>
    )
  return (
    <a
      href={tagHref(t.slug)}
      onClick={stop}
      data-tag={t.slug}
      data-parent={t.parent ?? ''}
      title={title ?? (t.parent ? `${t.label}: open this narrative` : `${t.label}: open this big narrative`)}
      className={`${cls} hover:brightness-95`}
      style={{ borderColor: c.border, background: c.wash, color: 'var(--color-ink)' }}
    >
      {inner}
    </a>
  )
}

/** Tags on the Brain Cam's dark frame: `size` the frame's font size for
 * them; `link` false in the broadcast. */
export function HudTags({ tags, size, link = true, style }: { tags: unknown; size: string; link?: boolean; style?: CSSProperties }) {
  const list = tagRefsOf(tags)
  if (!list.length) return null
  return (
    <span data-testid="hud-tags" className="inline-flex shrink-0 flex-wrap items-center" style={{ gap: '0.35em', fontSize: size, ...style }}>
      {list.map((t) => {
        const c = t.color ?? 'rgba(255,255,255,0.6)'
        const inner = (
          <>
            <span aria-hidden="true" className="inline-block shrink-0 rounded-full" style={{ width: '0.5em', height: '0.5em', background: c, boxShadow: `0 0 0.5em ${c}` }} />
            <span className="truncate">{t.label}</span>
          </>
        )
        const s: CSSProperties = { gap: '0.35em', padding: '0.05em 0.55em', borderColor: `color-mix(in srgb, ${c} 55%, transparent)`, background: 'rgba(0,0,0,0.35)', maxWidth: '14em', lineHeight: 1.35 }
        const cls = 'inline-flex items-center rounded-full border whitespace-nowrap text-white/90'
        return link ? (
          <a key={t.slug} href={tagHref(t.slug)} onClick={stop} data-tag={t.slug} className={`${cls} pointer-events-auto no-underline hover:text-white`} style={s} title={`${t.label}: open this narrative`}>
            {inner}
          </a>
        ) : (
          <span key={t.slug} data-tag={t.slug} className={cls} style={s}>
            {inner}
          </span>
        )
      })}
    </span>
  )
}
