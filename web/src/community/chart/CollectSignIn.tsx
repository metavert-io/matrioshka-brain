// Signing in to collect a coin's history from its chart (the same sign-in as
// Ask the Brain and the Developer keys): loaded only when "Collect its
// history" finds no session, so the wallet adapter never loads otherwise.
import { useEffect, useState } from 'react'
import { WalletShell } from '../../wallet'
import { publicRpc, type Network } from '../community'
import { communityInfo } from '../landing'
import { SignIn } from '../SignIn'

export default function CollectSignIn({ onSignedIn }: { onSignedIn: () => void }) {
  const [network, setNetwork] = useState<Network>('mainnet')
  useEffect(() => {
    void communityInfo().then((c) => c && setNetwork(c.network))
  }, [])
  return (
    <WalletShell endpoint={publicRpc(network)} autoConnect>
      <SignIn onSignedIn={onSignedIn} k="chart-collect-signin" label="Connect wallet to sign in" />
    </WalletShell>
  )
}
