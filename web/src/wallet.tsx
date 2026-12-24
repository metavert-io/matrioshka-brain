// The owner's wallet in the browser (C6): Phantom, Backpack, Solflare and
// any other Wallet Standard wallet, through @solana/wallet-adapter-react.
// The wallet signs and sends; this page never sees its key, and the brain
// never sees it either. The connection's endpoint is the cluster's public
// one: wallets that sign and send (all three do) use it only to know which
// cluster to send to. `autoConnect` reconnects the wallet chosen last
// (remembered by the adapter) when the page loads; a wallet does that
// silently only for a site it has already approved. Disconnecting forgets it.
import { useMemo, type ReactNode } from 'react'
import { ConnectionProvider, WalletProvider } from '@solana/wallet-adapter-react'

export function WalletShell({ endpoint, autoConnect = false, children }: { endpoint: string; autoConnect?: boolean; children: ReactNode }) {
  const wallets = useMemo(() => [], [])
  return (
    <ConnectionProvider endpoint={endpoint}>
      <WalletProvider wallets={wallets} autoConnect={autoConnect}>
        {children}
      </WalletProvider>
    </ConnectionProvider>
  )
}
