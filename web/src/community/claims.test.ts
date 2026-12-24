// What a pass is called (threat model TM-7, TM-53): never "passed", which
// reads as a safety rating; the checks that ran, and "not a safety rating".
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { NONE_FAILED_LABEL, RULE_OK, noneFailed, noneFailedLine, saysPassed } from './claims.ts'
import { TOUR_WHY } from './braincam/hud.ts'
import { KIND_LABEL, hourWords } from './braincam/mind.ts'
import { verdictCounts } from './check/check.ts'
import { passes } from './check/checkFixtures.ts'

const NOW = Date.parse('2026-12-20T14:00:00Z')

test('a pass reads as no failed check among the checks run, not a safety rating', () => {
  assert.equal(noneFailed(4, true), 'no failed check among 4 automated chain checks')
  assert.equal(noneFailedLine(1), 'No failed check among 1 automated check (not a safety rating)')
  assert.ok(saysPassed('$X passed the brain’s first checks'))
  assert.ok(!saysPassed(noneFailedLine(7)))
})

test('the Brain Cam and Check a coin never call a coin passed', () => {
  for (const s of [TOUR_WHY.passed, KIND_LABEL.passed, KIND_LABEL.take, NONE_FAILED_LABEL, RULE_OK, verdictCounts(passes(NOW))]) {
    assert.ok(!saysPassed(s), s)
  }
  assert.ok(!saysPassed(hourWords({ at: NOW, graduated: 0, found: 1, checked: 3, passed: 1, research: 0, system1: 0 }, 'UTC')))
})
