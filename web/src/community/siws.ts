// Sign in with Solana: GET a nonce and the message the brain built, check the
// message, have the wallet sign its exact bytes, POST the signature (base58).
// The brain checks it (ed25519 over those bytes, the nonce once only) and sets
// the session cookie, and the whole site learns who signed in (session.ts).
import { signInProblem } from './community.ts'
import { session } from './session.ts'

const ALPHABET = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'

/** Base58 (Bitcoin alphabet), as Solana writes signatures. */
export function base58(bytes: Uint8Array): string {
  const digits: number[] = []
  for (const byte of bytes) {
    let carry = byte
    for (let i = 0; i < digits.length; i++) {
      carry += digits[i] << 8
      digits[i] = carry % 58
      carry = (carry / 58) | 0
    }
    while (carry > 0) {
      digits.push(carry % 58)
      carry = (carry / 58) | 0
    }
  }
  let out = ''
  for (const byte of bytes) {
    if (byte !== 0) break
    out += '1'
  }
  for (let i = digits.length - 1; i >= 0; i--) out += ALPHABET[digits[i]]
  return out
}

export type SignInDeps = {
  nonce: (wallet: string) => Promise<{ nonce: string; message: string }>
  login: (wallet: string, signature: string, nonce: string) => Promise<unknown>
  signMessage: (bytes: Uint8Array) => Promise<Uint8Array>
  hostname: string
}

/** The whole sign-in; throws an Error whose message a person can read. */
export async function signIn(wallet: string, d: SignInDeps): Promise<void> {
  const n = await d.nonce(wallet)
  const problem = signInProblem(n.message, n.nonce, wallet, d.hostname)
  if (problem) throw new Error(problem)
  let signature: Uint8Array
  try {
    signature = await d.signMessage(new TextEncoder().encode(n.message))
  } catch (e) {
    throw new Error(`Your wallet didn't sign: ${(e as Error).message || 'refused'}.`)
  }
  await d.login(wallet, base58(signature), n.nonce)
  session.signedIn(wallet)
}
