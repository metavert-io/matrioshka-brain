// The owner's wallet as the mandate panel uses it (see wallet.tsx).
import { useEffect, useState } from 'react'
import { useConnection, useWallet } from '@solana/wallet-adapter-react'
import { WalletReadyState, type WalletName } from '@solana/wallet-adapter-base'
import { VersionedTransaction } from '@solana/web3.js'

/** Wallets to suggest when none is installed. */
export const SUGGESTED = [
  { name: 'Phantom', url: 'https://phantom.com/download' },
  { name: 'Backpack', url: 'https://backpack.app/download' },
  { name: 'Solflare', url: 'https://solflare.com/download' },
]

export type OwnerWallet = {
  wallets: { name: string; icon: string; installed: boolean }[]
  name: string | null
  address: string | null
  connecting: boolean
  error: string | null
  connectTo: (name: string) => void
  disconnect: () => void
  /** Signs and sends the unsigned transaction's bytes; returns its signature. */
  signAndSend: (bytes: Uint8Array) => Promise<string>
}

export function useOwnerWallet(): OwnerWallet {
  const w = useWallet()
  const { connection } = useConnection()
  const [want, setWant] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  // Selecting a wallet takes a render; connect once it is the selected one.
  useEffect(() => {
    if (!want || w.wallet?.adapter.name !== want || w.connected || w.connecting) return
    w.connect()
      .catch((e: Error) => setError(e.message || 'The wallet refused to connect.'))
      .finally(() => setWant(null))
  }, [want, w])
  return {
    wallets: w.wallets
      .filter((x) => x.readyState !== WalletReadyState.Unsupported)
      .map((x) => ({ name: x.adapter.name, icon: x.adapter.icon, installed: x.readyState === WalletReadyState.Installed || x.readyState === WalletReadyState.Loadable })),
    name: w.wallet?.adapter.name ?? null,
    address: w.publicKey?.toBase58() ?? null,
    connecting: w.connecting || want != null,
    error,
    connectTo: (name: string) => {
      setError(null)
      setWant(name)
      w.select(name as WalletName)
    },
    disconnect: () => {
      setError(null)
      void w.disconnect()
    },
    signAndSend: async (bytes: Uint8Array) => {
      const tx = VersionedTransaction.deserialize(bytes)
      return w.sendTransaction(tx, connection)
    },
  }
}
