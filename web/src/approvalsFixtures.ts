// Fixtures for the approvals section (unit tests and Playwright).
import type { Approval } from './approvals'

const NOW = Date.parse('2026-12-08T12:00:00Z')
const at = (h: number) => new Date(NOW + h * 3600_000).toISOString()

export const FIXTURE_NOW = NOW

const base = { decided_by: null, decided_at: null, reason: null, outcome: null, done_at: null }

export const pendingPromote: Approval = {
  ...base,
  id: 12,
  action: 'model.promote',
  summary: 'Promote the model gbdt-net-positive (3f9a0c1d2e4b…) from the paper tournament: beat momentum on stressed paper results',
  requested_by: 'agent:scout',
  created_at: at(-1),
  expires_at: at(23),
  status: 'pending',
  request: { hash: '3f9a0c1d2e4b'.padEnd(64, '0'), reason: 'beat momentum on stressed paper results' },
}

export const pendingKill: Approval = {
  ...base,
  id: 13,
  action: 'kill.off',
  summary: 'Turn the kill switch off, so policies may enter trades again.',
  requested_by: 'agent:ops',
  created_at: at(-0.5),
  expires_at: at(2),
  status: 'pending',
  request: {},
}

export const failedCalibration: Approval = {
  ...base,
  id: 9,
  action: 'calibrate.live',
  summary: 'Start the calibration trades with real money: up to 40 round trips of 0.02 SOL on pool 3 over 24 h, each beside a paper twin.',
  requested_by: 'agent:scout',
  created_at: at(-5),
  expires_at: at(19),
  status: 'failed',
  decided_by: 'owner',
  decided_at: at(-4),
  done_at: at(-4),
  outcome: {
    refused: "a calibration gate doesn't pass now, so nothing loaded",
    gates: [
      { gate: 'live', pass: false, detail: 'the engine reports no live executor' },
      { gate: 'devnet', pass: true, detail: 'devnet run recorded' },
    ],
  },
  request: { pools: [3], trades: 40, size_sol: 0.02, hours: 24 },
}

export const declinedMandate: Approval = {
  ...base,
  id: 8,
  action: 'mandate.change',
  summary: 'Change mandate.max_generated from 5 to 8',
  requested_by: 'agent:chat.5',
  created_at: at(-6),
  expires_at: at(18),
  status: 'declined',
  decided_by: 'owner',
  decided_at: at(-5.5),
  done_at: at(-5.5),
  reason: 'five is enough for now',
  request: { key: 'mandate.max_generated', value: 8, from: 5 },
}

export const list = [pendingKill, pendingPromote, failedCalibration, declinedMandate]
