// The chart tooltip's content, built as DOM nodes with text only (threat
// model TM-19): a series label, a value or a colour is never read as HTML,
// so a label that came from data can't add markup or script to the page.

/** One row: the series' label, its colour (a CSS colour) and its value in words. */
export type TooltipRow = { label: string; colour: string; value: string }

/** What the tooltip needs from a document (tests pass a small stand-in). */
export type Doc = Pick<Document, 'createElement'>

/** Replaces `el`'s content with the time and one line per row. */
export function fillTooltip(el: HTMLElement, doc: Doc, time: string, rows: TooltipRow[]): void {
  const head = doc.createElement('div')
  head.className = 'mb-1 text-muted'
  head.textContent = time
  const lines = rows.map((r) => {
    const line = doc.createElement('div')
    line.className = 'flex items-center justify-between gap-4'
    const name = doc.createElement('span')
    name.className = 'flex items-center gap-2'
    const dot = doc.createElement('span')
    dot.className = 'inline-block h-2 w-2 rounded-full'
    dot.style.background = r.colour
    const label = doc.createElement('span')
    label.textContent = r.label
    name.append(dot, label)
    const value = doc.createElement('span')
    value.className = 'num font-mono'
    value.textContent = r.value
    line.append(name, value)
    return line
  })
  el.replaceChildren(head, ...lines)
}
