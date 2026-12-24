// Loading skeletons for the narratives:
// quiet blocks shaped like what's coming (the treemap's area, the
// leaderboard's rows, a chart's frame, a narrative's page, Culture vs
// Pump), a faint band sweeping across them (skeleton.css: still under
// prefers-reduced-motion), under the page's own loading words. The words
// sit in a polite live region (`role=status`) and the skeleton under
// `aria-busy`, hidden from screen readers. Only for a first read: a new
// read of a page already drawn keeps it on screen, dimmed (no skeleton
// flash).
import type { CSSProperties, ReactNode } from 'react'
import './skeleton.css'

/** One block. */
export function Bone({ className = '', style }: { className?: string; style?: CSSProperties }) {
  return <span aria-hidden="true" className={`mb-bone ${className}`} style={style} />
}

/** The loading words (the page's `Notice` look, a quiet dot), said politely once. */
export function LoadingWords({ children }: { children: ReactNode }) {
  return (
    <p data-state="loading" role="status" aria-live="polite" className="flex items-center gap-2 py-1 text-sm text-muted">
      <span aria-hidden="true" className="inline-block h-2 w-2 shrink-0 rounded-full motion-safe:animate-pulse" style={{ background: 'var(--c-s1)' }} />
      {children}
    </p>
  )
}

/** A loading state: the words, then the skeleton (busy, hidden from screen readers). */
export function Loading({ words, testid, children }: { words: string; testid: string; children: ReactNode }) {
  return (
    <div data-testid={testid} data-loading="" aria-busy="true" className="flex flex-col gap-3">
      <LoadingWords>{words}</LoadingWords>
      <div aria-hidden="true" className="flex flex-col gap-6">
        {children}
      </div>
    </div>
  )
}

function Card({ children, testid }: { children: ReactNode; testid?: string }) {
  return (
    <div data-skeleton={testid} className="flex flex-col gap-3 rounded-[4px] border border-line bg-card p-4 sm:p-5">
      {children}
    </div>
  )
}

/** A card's heading and its note. */
function Head({ note = true, right }: { note?: boolean; right?: ReactNode }) {
  return (
    <div className="flex flex-wrap items-start justify-between gap-3">
      <div className="flex min-w-[10rem] flex-1 flex-col gap-2">
        <Bone className="h-4 w-40" />
        {note && <Bone className="h-3 w-full max-w-[34rem]" />}
      </div>
      {right}
    </div>
  )
}

/** The treemap's card: its heading, the measure switch, a mosaic where the blocks go, the legend. */
export function TreemapSkeleton() {
  return (
    <Card testid="treemap">
      <Head right={<Bone className="h-6 w-40" />} />
      <div className="grid h-[380px] grid-cols-6 grid-rows-4 gap-[2px] sm:h-[360px]">
        <Bone className="col-span-3 row-span-4 h-full" />
        <Bone className="col-span-3 row-span-2 h-full" />
        <Bone className="col-span-2 row-span-2 h-full" />
        <Bone className="col-span-1 row-span-1 h-full" />
        <Bone className="col-span-1 row-span-1 h-full" />
      </div>
      <div className="flex flex-wrap gap-3">
        {[0, 1, 2, 3, 4].map((i) => (
          <Bone key={i} className="h-3 w-20" />
        ))}
      </div>
    </Card>
  )
}

/** The leaderboard's card: its filters, then rows shaped like its rows. */
export function BoardSkeleton({ rows = 6 }: { rows?: number }) {
  return (
    <Card testid="board">
      <Bone className="h-4 w-28" />
      <div className="flex flex-wrap gap-1.5">
        {[10, 16, 14, 18, 12, 16].map((w, i) => (
          <Bone key={i} className="h-5 rounded-full" style={{ width: `${w * 0.25}rem` }} />
        ))}
      </div>
      <div className="flex flex-col divide-y divide-line">
        {Array.from({ length: rows }, (_, i) => (
          <div key={i} data-skeleton-row="" className="flex flex-wrap items-center gap-x-4 gap-y-2 py-2.5">
            <Bone className="h-3 w-5" />
            <Bone className="h-3 w-8" />
            <span className="flex min-w-0 flex-1 basis-56 flex-col gap-1.5">
              <Bone className="h-4" style={{ width: `${10 - (i % 3) * 2}rem` }} />
              <Bone className="h-3 w-48 max-w-full" />
            </span>
            <span className="flex basis-full flex-wrap items-center gap-x-4 gap-y-2 pl-[3.75rem] sm:basis-auto sm:pl-0">
              <Bone className="h-[22px] w-[72px]" />
              <Bone className="h-4 w-24" />
              <Bone className="h-3 w-28" />
              <Bone className="h-3 w-24" />
            </span>
          </div>
        ))}
      </div>
    </Card>
  )
}

/** A chart's card: its heading and a frame (recessive gridlines, the axis, a few marks where they go). */
export function ChartSkeleton({ testid, height = 340, marks = 'dots' }: { testid: string; height?: number; marks?: 'dots' | 'area' | 'none' }) {
  return (
    <Card testid={testid}>
      <Head />
      <div className="relative w-full" style={{ height }}>
        {[0, 1, 2, 3].map((i) => (
          <span key={i} aria-hidden="true" className="absolute right-0 left-10 border-t" style={{ top: `${8 + i * 26}%`, borderColor: 'var(--c-grid)' }} />
        ))}
        <span aria-hidden="true" className="absolute right-0 left-10 border-t" style={{ top: 'calc(100% - 28px)', borderColor: 'var(--c-axis)' }} />
        {[0, 1, 2, 3].map((i) => (
          <Bone key={i} className="absolute left-0 h-2.5 w-7" style={{ top: `calc(${8 + i * 26}% - 5px)` }} />
        ))}
        {marks === 'dots' &&
          [
            [22, 30, 44],
            [48, 52, 30],
            [66, 22, 56],
            [80, 60, 24],
            [36, 64, 18],
          ].map(([x, y, d], i) => <Bone key={i} className="absolute rounded-full" style={{ left: `${x}%`, top: `${y}%`, width: d, height: d }} />)}
        {marks === 'area' && <Bone className="absolute right-0 left-10" style={{ top: '8%', bottom: 28 }} />}
        <Bone className="absolute bottom-0 left-1/2 h-2.5 w-40 -translate-x-1/2" />
      </div>
    </Card>
  )
}

/** The index while its first read is on its way: the treemap, the leaderboard, the map. */
export function IndexSkeleton() {
  return (
    <>
      <TreemapSkeleton />
      <BoardSkeleton />
      <ChartSkeleton testid="map" />
    </>
  )
}

/** One narrative's page: what it is, who took part (four numbers, the days), how its coins held up, its coins. */
export function NarrativeSkeleton() {
  return (
    <>
      <div className="flex flex-col gap-2">
        <Bone className="h-3 w-full max-w-[40rem]" />
        <Bone className="h-3 w-2/3 max-w-[28rem]" />
      </div>
      <Card testid="took-part">
        <Bone className="h-4 w-48" />
        <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
          {[0, 1, 2, 3].map((i) => (
            <div key={i} className="flex flex-col gap-2 rounded-[3px] border border-line p-3">
              <Bone className="h-3 w-16" />
              <Bone className="h-6 w-20" />
              <Bone className="h-3 w-24 max-w-full" />
            </div>
          ))}
        </div>
        <div className="flex h-20 items-end gap-[3%]">
          {[40, 55, 35, 70, 90, 60, 80].map((h, i) => (
            <Bone key={i} className="flex-1" style={{ height: `${h}%` }} />
          ))}
        </div>
      </Card>
      <Card testid="survival">
        <Bone className="h-4 w-56" />
        <div className="grid gap-4 sm:grid-cols-2">
          {[0, 1].map((i) => (
            <div key={i} className="flex flex-col gap-2">
              <Bone className="h-3 w-24" />
              <Bone className="h-2 w-full rounded-full" />
            </div>
          ))}
        </div>
      </Card>
      <Card testid="coins">
        <Bone className="h-4 w-24" />
        {[0, 1, 2, 3].map((i) => (
          <div key={i} className="flex flex-wrap items-center gap-3 py-1">
            <Bone className="h-4 w-20" />
            <Bone className="h-3 flex-1 basis-56" />
            <Bone className="h-3 w-40" />
          </div>
        ))}
      </Card>
    </>
  )
}

/** Culture vs Pump: the quadrant's frame, the ranked narratives, the trends. */
export function CvpSkeleton() {
  return (
    <>
      <ChartSkeleton testid="quadrant" height={300} />
      <Card testid="ranked">
        <Head note={false} right={<Bone className="h-6 w-48" />} />
        {[0, 1, 2].map((i) => (
          <div key={i} className="flex gap-3 py-2">
            <Bone className="h-3 w-5" />
            <div className="flex flex-1 flex-col gap-2">
              <Bone className="h-4 w-40" />
              <Bone className="h-3 w-full max-w-[30rem]" />
            </div>
            <Bone className="h-7 w-10" />
          </div>
        ))}
      </Card>
      <Card testid="trends">
        <Head />
        {[0, 1, 2].map((i) => (
          <div key={i} className="flex flex-col gap-2 py-1 sm:flex-row sm:gap-4">
            <span className="flex flex-1 flex-col gap-1.5">
              <Bone className="h-4 w-3/4" />
              <Bone className="h-3 w-1/2" />
            </span>
            <Bone className="h-5 w-40" />
          </div>
        ))}
      </Card>
    </>
  )
}
