// Signing in for a holder's own facts on Check a coin (their trades, a share
// of their holding): the same sign-in as Ask the Brain, loaded only when a
// panel finds no session, so the wallet adapter never loads otherwise.
import { useEffect, useState } from 'react'
import { WalletShell } from '../../wallet'
import { publicRpc, type Network } from '../community'
import { communityInfo } from '../landing'
import { SignIn } from '../SignIn'

export default function FactsSignIn({ onSignedIn }: { onSignedIn: () => void }) {
  const [network, setNetwork] = useState<Network>('mainnet')
  useEffect(() => {
    void communityInfo().then((c) => c && setNetwork(c.network))
  }, [])
  return (
    <WalletShell endpoint={publicRpc(network)} autoConnect>
      <SignIn onSignedIn={onSignedIn} k="facts-signin" label="Connect wallet to sign in" />
    </WalletShell>
  )
}
