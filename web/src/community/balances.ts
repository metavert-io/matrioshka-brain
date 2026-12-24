// The header's wallet chip, as pure pieces: the connected wallet from Wallet
// Standard (the wallet the Holders page connected, found again on any page
// with a silent connect, which never prompts), and its MATRIOSHKA and SOL
// read in one getMultipleAccounts through this site's relay (the wallet, its
// token account, the mint for the decimals). Drawn by WalletChip.tsx.
import { TOKEN } from './site.ts'
import { ataAddress, decodeMintDecimals, decodeTokenAmount, rpc } from './chain.ts'
import { chainRpc } from './community.ts'

export type Balances = { address: string; tokens: number; sol: number }

/** What the chip reads of a Wallet Standard wallet. */
export type StdWallet = { name: string; chains: readonly string[]; accounts: readonly { address: string }[] }

type RpcAccount = { lamports: number; data: [string, string]; owner: string } | null
type Fetch = typeof fetch

const b64 = (s: string) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0))

/** The wallet's MATRIOSHKA (whole tokens) and SOL. */
export async function readBalances(address: string, a: { mint: string; tokenProgram: string }, url = chainRpc(), f: Fetch = fetch): Promise<Balances> {
  const ata = ataAddress(address, a.mint, a.tokenProgram)
  const res = await rpc<{ value: RpcAccount[] }>(url, 'getMultipleAccounts', [[address, ata, a.mint], { encoding: 'base64', commitment: 'confirmed' }], f)
  const [w, t, m] = res.value
  const decimals = m ? (decodeMintDecimals(b64(m.data[0])) ?? 6) : 6
  const raw = t ? (decodeTokenAmount(b64(t.data[0])) ?? 0n) : 0n
  return { address, tokens: Number(raw) / 10 ** decimals, sol: (w?.lamports ?? 0) / 1e9 }
}

/** The wallet the adapter chose last (its localStorage key, a JSON string). */
export function chosenWallet(storage: Pick<Storage, 'getItem'> | null = globalThis.localStorage ?? null): string | null {
  try {
    const v = JSON.parse(storage?.getItem('walletName') ?? 'null') as unknown
    return typeof v === 'string' ? v : null
  } catch {
    return null
  }
}

/** The connected Solana account: the chosen wallet's first, else any
 * Solana wallet's that has one. */
export function connectedAccount(wallets: readonly StdWallet[], chosen: string | null): string | null {
  const sol = wallets.filter((w) => w.chains.some((c) => c.startsWith('solana:')))
  const w = sol.find((x) => x.name === chosen && x.accounts.length > 0) ?? sol.find((x) => x.accounts.length > 0)
  return w?.accounts[0]?.address ?? null
}

/** "12.3M MATRIOSHKA · 0.42 SOL". */
export function balanceWords(b: Pick<Balances, 'tokens' | 'sol'>, tokensShort: (n: number) => string): string {
  const sol = b.sol >= 100 ? Math.round(b.sol).toLocaleString('en-US') : b.sol >= 1 ? b.sol.toFixed(2) : b.sol === 0 ? '0' : b.sol.toFixed(3)
  return `${tokensShort(b.tokens)} ${TOKEN} · ${sol} SOL`
}
