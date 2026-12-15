// The owner's wallet in the browser (C6): Phantom, Backpack, Solflare and
// any other Wallet Standard wallet, through @solana/wallet-adapter-react.
// The wallet signs and sends; this page never sees its key, and the brain
// never sees it either. The connection's endpoint is the cluster's public
// one: wallets that sign and send (all three do) use it only to know which
// cluster to send to.
import { useMemo, type ReactNode } from 'react'
import { ConnectionProvider, WalletProvider } from '@solana/wallet-adapter-react'

export function WalletShell({ endpoint, children }: { endpoint: string; children: ReactNode }) {
  const wallets = useMemo(() => [], [])
  return (
    <ConnectionProvider endpoint={endpoint}>
      <WalletProvider wallets={wallets} autoConnect={false}>
        {children}
      </WalletProvider>
    </ConnectionProvider>
  )
}
