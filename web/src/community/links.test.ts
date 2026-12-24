// node --test src/community/links.test.ts
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { IMAGE_HOSTS, httpsImage, isAddress, isSignature, solscanLink } from './links.ts'

const MINT = '9HPjA1uhgKdtGet6DRQaKX7LRNGRKpTEH7M9bcNEpump'
const SIG = '5'.repeat(87) + 'k'

test('coin images come from CoinGecko’s CDNs over https only', () => {
  assert.equal(httpsImage('https://coin-images.coingecko.com/coins/images/1/small/x.png'), 'https://coin-images.coingecko.com/coins/images/1/small/x.png')
  assert.equal(httpsImage('https://assets.coingecko.com/coins/images/2/small/y.png'), 'https://assets.coingecko.com/coins/images/2/small/y.png')
  for (const bad of [
    'http://example.com/x.png',
    'https://x.example/x.png',
    'https://ipfs.io/ipfs/Qm',
    'https://coin-images.coingecko.com.evil.example/x.png',
    'https://user@coin-images.coingecko.com/x.png',
    'https://coin-images.coingecko.com:8443/x.png',
    'http://coin-images.coingecko.com/x.png',
    'javascript:alert(1)',
    'data:image/svg+xml;base64,PHN2Zz4=',
    '//evil.example/x.png',
    'missing.png',
    '',
    null,
    undefined,
    42,
    `https://coin-images.coingecko.com/${'a'.repeat(3000)}`,
  ]) {
    assert.equal(httpsImage(bad), null, String(bad))
  }
})

test('img-src is this site, data:, blob: and the coin image hosts, nothing wider', () => {
  const headers = JSON.parse(readFileSync(new URL('../../security-headers.json', import.meta.url), 'utf8')) as Record<string, string>
  const img = headers['Content-Security-Policy']
    .split(';')
    .map((d) => d.trim().split(/\s+/))
    .find((d) => d[0] === 'img-src')
  assert.deepEqual(img?.slice(1), ["'self'", 'data:', 'blob:', ...IMAGE_HOSTS.map((h) => `https://${h}`)])
})

test('explorer links only for real addresses and signatures, encoded', () => {
  assert.ok(isAddress(MINT))
  assert.ok(isSignature(SIG))
  assert.equal(solscanLink('token', MINT), `https://solscan.io/token/${MINT}`)
  assert.equal(solscanLink('account', MINT, true), `https://solscan.io/account/${MINT}?cluster=devnet`)
  assert.equal(solscanLink('tx', SIG), `https://solscan.io/tx/${SIG}`)
  for (const bad of ['../../evil', `${MINT}/../../x`, `${MINT}?x=1`, 'abc', 'O0Il'.repeat(10), '', null]) {
    assert.equal(solscanLink('account', bad), null, String(bad))
    assert.equal(solscanLink('tx', bad), null, String(bad))
  }
  // An address isn't a signature, and the other way round.
  assert.equal(solscanLink('tx', MINT), null)
  assert.equal(solscanLink('account', SIG), null)
})
