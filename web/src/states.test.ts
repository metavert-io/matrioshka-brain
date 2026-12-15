import { test } from 'node:test'
import assert from 'node:assert/strict'
import { cantLoad, plainError } from './states.ts'
import { hideIntro, INTRO_KEY, introHidden } from './intro.ts'

test('API errors read as plain words', () => {
  assert.equal(plainError('/v1/universe: HTTP 502'), 'the brain had a problem answering (HTTP 502)')
  assert.equal(plainError('/approvals: HTTP 403'), 'the owner token was not accepted')
  assert.equal(plainError('/agent/describe/memo/9: HTTP 404'), 'the brain has no such thing (HTTP 404)')
  assert.equal(plainError('/x: HTTP 400'), 'the brain refused the request (HTTP 400)')
  assert.equal(plainError('Failed to fetch'), "the brain didn't answer; it may be restarting")
  // The brain's own words pass through.
  assert.equal(plainError('database unavailable'), 'database unavailable')
  assert.equal(cantLoad('the pools', '/v1/universe: HTTP 500'), "Can't load the pools: the brain had a problem answering (HTTP 500). This page tries again by itself.")
})

test('the introduction stays hidden once hidden, and storage errors never throw', () => {
  const m = new Map<string, string>()
  const store = { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v) }
  assert.equal(introHidden(store), false)
  hideIntro(store)
  assert.equal(m.get(INTRO_KEY), '1')
  assert.equal(introHidden(store), true)
  const broken = {
    getItem: () => {
      throw new Error('blocked')
    },
    setItem: () => {
      throw new Error('blocked')
    },
  }
  assert.equal(introHidden(broken), false)
  assert.doesNotThrow(() => hideIntro(broken))
  assert.equal(introHidden(null), false)
})
