/** Joins per-key point lists on a shared time axis. */
export function align(lists: [number, number][][]): { x: number[]; ys: (number | null)[][] } {
  const xs = [...new Set(lists.flatMap((l) => l.map((p) => p[0])))].sort((a, b) => a - b)
  const at = new Map(xs.map((t, i) => [t, i]))
  const ys = lists.map((l) => {
    const out: (number | null)[] = new Array(xs.length).fill(null)
    for (const [t, v] of l) out[at.get(t)!] = v
    return out
  })
  return { x: xs, ys }
}
