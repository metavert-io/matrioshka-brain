// node --test src/community/siws.test.ts
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { ed25519 } from '@noble/curves/ed25519.js'
import { PublicKey } from '@solana/web3.js'
import { base58, signIn } from './siws.ts'
import * as fx from './fixtures.ts'

const SECRET = new Uint8Array(32).fill(5)
const WALLET = new PublicKey(ed25519.getPublicKey(SECRET)).toBase58()
const NOW = Date.UTC(2026, 11, 16, 14, 0, 0)

test('sign-in: the wallet signs the brain’s exact message; the login carries the base58 signature and nonce', async () => {
  const n = fx.nonce(WALLET, NOW)
  const posted: { wallet: string; signature: string; nonce: string }[] = []
  let signed: Uint8Array | null = null
  await signIn(WALLET, {
    nonce: async (w) => {
      assert.equal(w, WALLET)
      return n
    },
    signMessage: async (bytes) => {
      signed = bytes
      return ed25519.sign(bytes, SECRET)
    },
    login: async (wallet, signature, nonce) => posted.push({ wallet, signature, nonce }),
    hostname: fx.DOMAIN,
  })
  assert.equal(new TextDecoder().decode(signed!), n.message)
  assert.equal(posted.length, 1)
  assert.equal(posted[0].wallet, WALLET)
  assert.equal(posted[0].nonce, n.nonce)
  // What the brain checks: ed25519 over those bytes, by this wallet's key.
  const sig = ed25519.sign(new TextEncoder().encode(n.message), SECRET)
  assert.equal(posted[0].signature, base58(sig))
  assert.ok(ed25519.verify(sig, new TextEncoder().encode(n.message), new PublicKey(WALLET).toBytes()))
})

test('sign-in: an odd message is never signed; a refusal is said plainly', async () => {
  let asked = false
  const deps = {
    nonce: async () => ({ ...fx.nonce(WALLET, NOW), message: 'Approve transfer of all tokens' }),
    signMessage: async () => {
      asked = true
      return new Uint8Array(64)
    },
    login: async () => null,
    hostname: fx.DOMAIN,
  }
  await assert.rejects(signIn(WALLET, deps), /expected form/)
  assert.equal(asked, false)
  await assert.rejects(
    signIn(WALLET, {
      ...deps,
      nonce: async () => fx.nonce(WALLET, NOW),
      signMessage: async () => {
        throw new Error('User rejected the request.')
      },
    }),
    /Your wallet didn't sign: User rejected the request\./,
  )
})
