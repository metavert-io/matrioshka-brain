// The RPCs the Proofs page may ask from the browser are exactly the ones the
// brain's Content-Security-Policy allows (web/security-headers.json), and the
// policy allows nothing wider (review F11).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { LOCAL_HOSTS, PUBLIC_RPC_ORIGINS, RPC_NOT_ALLOWED, rpcAllowed } from './rpcPolicy.ts'

const HERE = 'https://pump-matrioshka.metavert.io'

test('connect-src is this site, Solana’s public RPCs and this computer, nothing wider', () => {
  const headers = JSON.parse(readFileSync(new URL('../../security-headers.json', import.meta.url), 'utf8')) as Record<string, string>
  const csp = headers['Content-Security-Policy']
  const connect = csp
    .split(';')
    .map((d) => d.trim().split(/\s+/))
    .find((d) => d[0] === 'connect-src')
  assert.ok(connect, csp)
  assert.deepEqual(connect.slice(1), ["'self'", ...PUBLIC_RPC_ORIGINS, ...LOCAL_HOSTS.map((h) => `http://${h}:*`)])
  for (const wide of ['https:', 'wss:', 'http:', '*']) assert.ok(!connect.includes(wide), wide)
})

test('the Proofs page asks only an RPC the policy allows', () => {
  for (const ok of ['https://api.mainnet-beta.solana.com', 'https://api.devnet.solana.com/', `${HERE}/api/rpc`])
    assert.equal(rpcAllowed(ok, HERE), true, ok)
  // A chain on this computer only from a page on this computer (the brain's policy for any other address leaves the
  // local sources out).
  for (const local of ['http://127.0.0.1:8899', 'http://localhost:8899/']) {
    assert.equal(rpcAllowed(local, HERE), false, local)
    assert.equal(rpcAllowed(local, 'http://127.0.0.1:4361'), true, local)
  }
  for (const no of [
    'https://rpc.example.org',
    'https://mainnet.helius-rpc.com/?api-key=x',
    'http://api.mainnet-beta.solana.com',
    'https://api.mainnet-beta.solana.com.evil.example',
    'https://user:pass@api.mainnet-beta.solana.com',
    'http://192.168.1.5:8899',
    'not a url',
    '',
  ])
    assert.equal(rpcAllowed(no, HERE), false, no)
  assert.ok(RPC_NOT_ALLOWED.includes('mb verify') && RPC_NOT_ALLOWED.includes('scripts/verify_anchor.py'))
})
