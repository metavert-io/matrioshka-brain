import { test } from 'node:test'
import assert from 'node:assert/strict'
import { RELOAD_KEY, reloadOnStaleBuild } from './reload.ts'

function fakes() {
  const target = new EventTarget()
  let reloads = 0
  const win = Object.assign(target, { location: { reload: () => void reloads++ } })
  const kept = new Map<string, string>()
  const store = { getItem: (k: string) => kept.get(k) ?? null, setItem: (k: string, v: string) => void kept.set(k, v) }
  return { win, store, kept, reloads: () => reloads }
}

test('a page left open across a deploy reloads once to get the new build', () => {
  const f = fakes()
  let t = 1_000_000
  reloadOnStaleBuild(f.win, f.store, () => t)
  const fail = () => {
    const e = new Event('vite:preloadError', { cancelable: true })
    f.win.dispatchEvent(e)
    return e.defaultPrevented
  }
  assert.equal(fail(), true, 'the error is handled')
  assert.equal(f.reloads(), 1)
  assert.equal(f.kept.get(RELOAD_KEY), String(t))
  // Failing again within a minute: no loop, the error shows.
  t += 30_000
  assert.equal(fail(), false)
  assert.equal(f.reloads(), 1)
  // A minute later (a second deploy, say): reload again.
  t += 40_000
  fail()
  assert.equal(f.reloads(), 2)
})
