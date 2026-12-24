// A Wallet Standard wallet in the page for the e2e checks that sign in
// (developers.spec.ts): it connects as `address`, signs any message with a
// fixed signature (the mocked brain accepts it), and sends nothing anywhere.
// community.spec.ts has its own, which signs for real.
import type { Page } from '@playwright/test'

export async function mockWallet(page: Page, address: string) {
  await page.addInitScript((addr: string) => {
    const account = { address: addr, publicKey: new Uint8Array(32).fill(5), chains: ['solana:mainnet', 'solana:devnet'], features: ['solana:signAndSendTransaction', 'solana:signTransaction', 'solana:signMessage'] }
    let accounts: (typeof account)[] = []
    const listeners: ((p: unknown) => void)[] = []
    const wallet = {
      version: '1.0.0',
      name: 'Test Wallet',
      icon: 'data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAxIDEiLz4=',
      chains: ['solana:mainnet', 'solana:devnet'],
      get accounts() {
        return accounts
      },
      features: {
        'standard:connect': {
          version: '1.0.0',
          connect: async (input?: { silent?: boolean }) => {
            if (input?.silent && localStorage.getItem('__testWalletApproved') !== '1') throw new Error('not approved for this site')
            localStorage.setItem('__testWalletApproved', '1')
            accounts = [account]
            for (const l of listeners) l({ accounts })
            return { accounts }
          },
        },
        'standard:disconnect': {
          version: '1.0.0',
          disconnect: async () => {
            accounts = []
            for (const l of listeners) l({ accounts })
          },
        },
        'standard:events': {
          version: '1.0.0',
          on: (_e: string, l: (p: unknown) => void) => {
            listeners.push(l)
            return () => listeners.splice(listeners.indexOf(l), 1)
          },
        },
        // The wallet adapter lists only wallets that can sign transactions; these are never called here.
        'solana:signTransaction': {
          version: '1.0.0',
          supportedTransactionVersions: ['legacy', 0],
          signTransaction: async () => {
            throw new Error('not in these tests')
          },
        },
        'solana:signAndSendTransaction': {
          version: '1.0.0',
          supportedTransactionVersions: ['legacy', 0],
          signAndSendTransaction: async () => {
            throw new Error('not in these tests')
          },
        },
        'solana:signMessage': {
          version: '1.0.0',
          signMessage: async (...inputs: { message: Uint8Array }[]) => inputs.map((i) => ({ signedMessage: i.message, signature: new Uint8Array(64).fill(7) })),
        },
      },
    }
    const callback = ({ register }: { register: (w: unknown) => void }) => register(wallet)
    window.dispatchEvent(new CustomEvent('wallet-standard:register-wallet', { detail: callback }))
    window.addEventListener('wallet-standard:app-ready', (e) => callback((e as CustomEvent).detail))
  }, address)
}
