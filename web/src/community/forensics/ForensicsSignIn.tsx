// Signing in from Wallet Forensics' gate (the same sign-in as Ask the Brain
// and Check a coin's own facts): loaded only when the gate asks for it, so
// the wallet adapter never loads for a holder already signed in. `fresh`
// (the gate's "Use another wallet", after signing out): no wallet is
// reconnected by itself, so the visitor picks the one to sign in with.
import { useEffect, useState } from 'react'
import { WalletShell } from '../../wallet'
import { publicRpc, type Network } from '../community'
import { communityInfo } from '../landing'
import { SignIn } from '../SignIn'

export default function ForensicsSignIn({ onSignedIn, fresh = false }: { onSignedIn: () => void; fresh?: boolean }) {
  const [network, setNetwork] = useState<Network>('mainnet')
  useEffect(() => {
    void communityInfo().then((c) => c && setNetwork(c.network))
  }, [])
  return (
    <WalletShell endpoint={publicRpc(network)} autoConnect={!fresh}>
      <SignIn onSignedIn={onSignedIn} k="forensics-signin" label={fresh ? 'Connect another wallet to sign in' : 'Connect wallet to sign in'} />
    </WalletShell>
  )
}
