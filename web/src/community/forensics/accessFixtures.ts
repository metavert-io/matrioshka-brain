// Wallet Forensics' gate (GET /api/community/forensics/access): for now the
// section is for MATRIOSHKA holders. Three visitors, in the shape and words
// crates/service/tests/community_dev.rs (wallet_forensics_is_for_holders_for_now)
// checks the brain answers with: a holder of the minimum (open), a visitor
// signed out, and a wallet signed in below the minimum (150,000 of 200,000:
// enough for Ask, not for this).

export const MINT = '9HPjA1uhgKdtGet6DRQaKX7LRNGRKpTEH7M9bcNEpump'
export const SIGNED = '5EiWvT6QnZ2c1pGq8uXbYv9rJmKh3sDfLa7oPw1W1kw'

export const accessHolder = {
  format: 'ownership/2',
  open: true,
  signed_in: true,
  wallet: SIGNED,
  min_hold: 200000,
  have: null,
  code: null,
  words: null,
  token: { mint: MINT },
}

export const accessSignedOut = {
  format: 'ownership/2',
  open: false,
  signed_in: false,
  wallet: null,
  min_hold: 200000,
  have: null,
  code: 'signed_out',
  words: 'Wallet Forensics is currently for MATRIOSHKA holders: sign in with a wallet holding or staking at least 200,000 MATRIOSHKA.',
  token: { mint: MINT },
}

export const accessBelow = {
  format: 'ownership/2',
  open: false,
  signed_in: true,
  wallet: SIGNED,
  min_hold: 200000,
  have: 150000,
  code: 'not_holder',
  words: 'Wallet Forensics is currently for wallets holding or staking at least 200,000 MATRIOSHKA; this wallet has 150,000.',
  token: { mint: MINT },
}

export const accessUnread = {
  ...accessBelow,
  have: null,
  code: 'chain',
  words: 'The chain couldn’t be read just now; try again shortly.',
}
