// TM-19: the chart tooltip is built from text nodes, never HTML, and no
// code in the app writes HTML from a string.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync, readdirSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { fillTooltip, type Doc } from './components/chartTooltip.ts'

const SRC = new URL('.', import.meta.url).pathname

/** A small stand-in for the DOM: elements with text, children, a class and a style. */
type Node = { tag: string; className: string; textContent: string; style: { background: string }; children: Node[]; append: (...n: Node[]) => void; replaceChildren: (...n: Node[]) => void; innerHTML?: string }
const el = (tag: string): Node => {
  const n: Node = {
    tag,
    className: '',
    textContent: '',
    style: { background: '' },
    children: [],
    append: (...c) => void n.children.push(...c),
    replaceChildren: (...c) => void (n.children = [...c]),
  }
  return n
}
const doc = { createElement: (t: string) => el(t) } as unknown as Doc

test('a series label from data is text in the tooltip, never markup', () => {
  const box = el('div')
  const label = '<img src=x onerror="alert(1)">'
  fillTooltip(box as unknown as HTMLElement, doc, 'Dec 20, 03:41:14', [
    { label, colour: 'rgb(1, 2, 3)', value: '12.5' },
    { label: 'Pool SOL', colour: 'red', value: '–' },
  ])
  assert.equal(box.innerHTML, undefined)
  assert.equal(box.children.length, 3)
  assert.equal(box.children[0].textContent, 'Dec 20, 03:41:14')
  const [name, value] = box.children[1].children
  assert.equal(name.children[0].style.background, 'rgb(1, 2, 3)')
  assert.equal(name.children[1].textContent, label)
  assert.equal(name.children[1].children.length, 0)
  assert.equal(value.textContent, '12.5')
  assert.equal(box.children[2].children[1].textContent, '–')
})

const files = (dir: string): string[] =>
  readdirSync(dir).flatMap((f) => {
    const p = join(dir, f)
    if (statSync(p).isDirectory()) return files(p)
    return /\.(ts|tsx)$/.test(f) && !/\.test\.ts$/.test(f) ? [p] : []
  })

test('no code in the app writes HTML from a string', () => {
  const sinks = /\.innerHTML\s*=|\.outerHTML\s*=|insertAdjacentHTML\(|dangerouslySetInnerHTML|document\.write\(/
  const found = files(SRC).filter((f) => sinks.test(readFileSync(f, 'utf8')))
  assert.deepEqual(found, [])
})
