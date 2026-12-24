// node --test src/community/credit.test.ts
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { hasSolanaFeeds, onChainCredit } from './credit.ts'

const feed = (state: string, detail: string) => ({ state, detail, events: 0, age_s: null, last_event_at: null, stale: false })
const noKey = { feeds: { solana_rpc: feed('idle', 'needs a Solana RPC key: set HELIUS_API_KEY') } }
const withKey = { feeds: { solana_rpc: feed('ok', 'connected') } }

test('the footer credits Helius only while the brain has its Solana feeds', () => {
  assert.equal(hasSolanaFeeds(withKey), true)
  assert.equal(hasSolanaFeeds({ feeds: { solana_rpc: feed('failing', 'HTTP 503') } }), true, 'a key that fails is still Helius')
  assert.equal(hasSolanaFeeds(noKey), false)
  assert.equal(hasSolanaFeeds({ feeds: {} }), false)
  assert.equal(hasSolanaFeeds(null), false)

  // Upstream's wording, unchanged, when the feeds run.
  assert.equal(onChainCredit(withKey, 'on'), ' On-chain data from Solana mainnet via Helius.')
  assert.equal(onChainCredit(withKey, 'off'), ' On-chain data from Solana mainnet via Helius.')
  // No key: the stakes come from Solana's public RPC; nothing on-chain otherwise.
  assert.equal(onChainCredit(noKey, 'on'), ' Stakes read from Solana through its public RPC.')
  assert.equal(onChainCredit(noKey, 'off'), '')
  assert.equal(onChainCredit(noKey, 'unknown'), '')
  // Before the status arrives, nothing is claimed.
  assert.equal(onChainCredit(null, 'on'), '')
})
