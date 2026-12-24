// The holder's staking transactions, built in the browser with Streamflow's
// official SDK (@streamflow/staking, pinned) against our pools, with the
// Token-2022 program throughout. The holder's wallet signs and sends; the
// brain never sees these transactions.
//
//   stake    SDK prepareStakeInstructions (duration = the pool's min_duration,
//            1 s in our tier pools, so the lock is all in the countdown),
//            after an idempotent create of the holder's receipt account (the
//            pool's stake mint): the program requires it, the SDK doesn't
//            open it, so a holder's first stake in a pool failed on devnet
//            (AccountNotInitialized on `to`)
//   request  the SDK has no helper for request_unstake (13.5.0), so it is
//            built through the SDK's own Anchor program, from the IDL the SDK
//            ships: client.programs.stakePoolProgram.methods.requestUnstake()
//   unstake  SDK prepareUnstakeInstructions with shouldClose (the entry and
//            the receipt account close, so their rent comes back), after an
//            idempotent create of the holder's token account in case it was
//            closed while the stake ran
//
// The SDK is large (Anchor), so it loads only when a holder builds one. Parts
// of it use Node's global Buffer, which browsers lack: the `buffer` package
// (the one web3.js already bundles) stands in before the SDK loads.
import { PublicKey, TransactionInstruction, TransactionMessage, VersionedTransaction, type Keypair } from '@solana/web3.js'
import { ATA_PROGRAM, SYSTEM_PROGRAM, TOKEN_2022, ataAddress, stakeEntryAddress } from './chain.ts'
import type { Network } from './community.ts'

export type StakePlan =
  | { kind: 'stake'; pool: string; days: number; nonce: number; amountRaw: bigint; duration: number }
  | { kind: 'request'; pool: string; days: number; nonce: number }
  | { kind: 'unstake'; pool: string; days: number; nonce: number }

export type StakeContext = { rpc: string; network: Network; program: string; mint: string; wallet: string }

export type Built = { tx: VersionedTransaction; blockhash: string; lastValidBlockHeight: number }

/** The Associated Token program's CreateIdempotent: opens `owner`'s account for `mint` if missing. */
export function createAtaIdempotent(payer: string, owner: string, mint: string, tokenProgram = TOKEN_2022): TransactionInstruction {
  return new TransactionInstruction({
    programId: new PublicKey(ATA_PROGRAM),
    keys: [
      { pubkey: new PublicKey(payer), isSigner: true, isWritable: true },
      { pubkey: new PublicKey(ataAddress(owner, mint, tokenProgram)), isSigner: false, isWritable: true },
      { pubkey: new PublicKey(owner), isSigner: false, isWritable: false },
      { pubkey: new PublicKey(mint), isSigner: false, isWritable: false },
      { pubkey: new PublicKey(SYSTEM_PROGRAM), isSigner: false, isWritable: false },
      { pubkey: new PublicKey(tokenProgram), isSigner: false, isWritable: false },
    ],
    data: new Uint8Array([1]) as unknown as TransactionInstruction['data'],
  })
}

/** The SDK and bn.js, with a global Buffer in place first. */
async function loadSdk() {
  const g = globalThis as { Buffer?: unknown }
  g.Buffer ??= (await import('buffer')).Buffer
  return Promise.all([import('@streamflow/staking'), import('bn.js')])
}

/** Builds the plan's transaction (v0, the holder pays), unsigned. */
export async function buildStakingTx(plan: StakePlan, ctx: StakeContext): Promise<Built> {
  const [{ SolanaStakingClient }, { default: BN }] = await loadSdk()
  const client = new SolanaStakingClient({ clusterUrl: ctx.rpc, cluster: ctx.network as never, programIds: { stakePool: ctx.program } })
  const wallet = new PublicKey(ctx.wallet)
  // The prepare* calls read only the invoker's public key; the wallet signs later.
  const ext = { invoker: { publicKey: wallet } as unknown as Keypair }
  let ixs: TransactionInstruction[]
  if (plan.kind === 'stake') {
    const stake = (
      await client.prepareStakeInstructions(
        { stakePool: plan.pool, stakePoolMint: ctx.mint, nonce: plan.nonce, amount: new BN(plan.amountRaw.toString()), duration: new BN(plan.duration), tokenProgramId: TOKEN_2022 },
        ext,
      )
    ).ixs
    // IDL order: stake_pool, stake_entry, from, vault, to, payer, authority, mint, stake_mint, …
    const keys = stake[0].keys.map((k) => k.pubkey.toBase58())
    const receipt = createAtaIdempotent(ctx.wallet, ctx.wallet, keys[8])
    if (receipt.keys[1].pubkey.toBase58() !== keys[4]) throw new Error('The stake’s receipt account isn’t this wallet’s own, so it wasn’t built.')
    ixs = [receipt, ...stake]
  } else if (plan.kind === 'unstake') {
    const unstake = (await client.prepareUnstakeInstructions({ stakePool: plan.pool, stakePoolMint: ctx.mint, nonce: plan.nonce, tokenProgramId: TOKEN_2022, shouldClose: true }, ext)).ixs
    ixs = [createAtaIdempotent(ctx.wallet, ctx.wallet, ctx.mint), ...unstake]
  } else {
    const stakeEntry = stakeEntryAddress(plan.pool, ctx.wallet, plan.nonce, ctx.program)
    ixs = [await client.programs.stakePoolProgram.methods.requestUnstake().accountsPartial({ stakePool: plan.pool, stakeEntry, authority: wallet }).instruction()]
  }
  const { blockhash, lastValidBlockHeight } = await client.connection.getLatestBlockhash('confirmed')
  const message = new TransactionMessage({ payerKey: wallet, recentBlockhash: blockhash, instructions: ixs }).compileToV0Message()
  return { tx: new VersionedTransaction(message), blockhash, lastValidBlockHeight }
}

/** The instruction names our transactions carry, by their 8-byte discriminators (from the IDL). */
export const DISCRIMINATORS = {
  stake: [206, 176, 202, 18, 200, 209, 179, 108],
  request_unstake: [44, 154, 110, 253, 160, 202, 54, 34],
  unstake: [90, 95, 107, 42, 205, 124, 50, 225],
} as const
