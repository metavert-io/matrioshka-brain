// "Verify on Solana" in the community edition (one-line hooks in views/Proofs.tsx). Mainnet's public RPC answers
// HTTP 403 to any web page (a browser always sends an Origin), so a mainnet proof is checked through this site's
// Solana relay (community/relay.rs) — but only while the community edition is on and its relay reads the proof's own
// network; otherwise the page asks the network's public RPC as before. A check through the relay trusts this site to
// pass Solana's answer on, so the page says so and points at the ways that don't (the transaction on Solana Explorer,
// `mb verify` or scripts/verify_anchor.py against any RPC). No state here beyond the hook.
import { useEffect, useState } from 'react'
import { explorerUrl, hostOf } from '../proofs'
import { short } from '../format'
import { chainRpc } from './community'
import { communityInfo } from './landing'

/** What the Proofs page says above every proof. */
export const PROOFS_NOTE =
  'Every decision the engine journals, every policy version, model, memo and proposal is committed on Solana in batches, so none of them can be changed or back-dated afterwards. Look up a record to check it yourself in your browser; where the check has to go through this site (Solana’s public mainnet RPC refuses web pages), the page says so and how to check without trusting this brain.'

/** This site's Solana relay for proofs on `network`: only while the community edition is on and its relay reads that
 * network; null otherwise (and until the community settings are known), so the page asks the public RPC. */
export function useRelayFor(network: string): string | null {
  const [relay, setRelay] = useState<string | null>(null)
  useEffect(() => {
    let live = true
    void communityInfo().then((c) => {
      if (live) setRelay(c && c.network === network ? chainRpc() : null)
    })
    return () => {
      live = false
    }
  }, [network])
  return relay
}

/** Whether `url` is this site's relay. */
export const isRelay = (url: string) => url === chainRpc()

/** fetch for the relay: its own plain words (a JSON `{error}` with a refusal) reach the page as the RPC's refusal,
 * never as a bare "HTTP 502"; a limit (429) stays one. */
export const relayFetch: typeof fetch = async (input, init) => {
  const r = await fetch(input, init)
  if (r.ok || r.status === 429) return r
  const v = (await r.clone().json().catch(() => null)) as { error?: unknown } | null
  if (typeof v?.error !== 'string') return r
  return new Response(JSON.stringify({ jsonrpc: '2.0', id: 1, error: { message: v.error } }), { status: 200, headers: { 'content-type': 'application/json' } })
}

/** An error's words for `url`: the relay is named for what it is, never as this site's bare host. */
export function relayWords(message: string, url: string): string {
  return isRelay(url) ? message.split(hostOf(url)).join('this site’s Solana relay') : message
}

/** The verdict's words: through the relay it says so. */
export function verifiedLabel(batch: number, viaRelay: boolean): string {
  const base = `Verified on Solana: this record was committed in batch ${batch}, and the record shown here is exactly what was committed.`
  return viaRelay ? `${base} Solana’s answer came through this site’s relay.` : base
}

/** What the button asks, through the relay: and that the check trusts this site, with the ways that don't. */
export function RelayAsks({ signature, network }: { signature: string; network: string }) {
  return (
    <span className="text-xs text-muted" data-k="via-relay">
      Asks Solana for transaction {short(signature)} through this site’s relay (Solana’s public RPC refuses web pages), so this check trusts this
      site to pass Solana’s answer on. To check without trusting it, open{' '}
      <a href={explorerUrl('tx', signature, network)} target="_blank" rel="noreferrer">
        the transaction on Solana Explorer
      </a>
      , or run <code>mb verify</code> or <code>scripts/verify_anchor.py</code> against any RPC.
    </span>
  )
}
