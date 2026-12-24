// A stacked bar's colours (charts/stacked.tsx and its legend in AskChart).
import type { BarChart } from '../ask'
import { seriesColor } from './hooks'

/** A graduate's state keeps its meaning in colour (alive in the up colour, dead in the down colour, dying between);
 * any other series takes the series colours in order. The legend and the tooltip name every part, so colour is
 * never the only cue. */
const STATES: Record<string, string> = { alive: 'var(--c-up)', dying: 'var(--c-s2)', dead: 'var(--c-down)' }
export const stackColor = (c: BarChart, k: number) => STATES[c.series[k]?.key ?? ''] ?? seriesColor(k)

