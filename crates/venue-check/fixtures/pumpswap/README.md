# PumpSwap fixtures

The real PumpSwap program, the Pump Fees program it calls for its fee rates, and every
account a v1 swap in two pools touches, copied from Solana mainnet. `tests/pumpswap.rs`
runs the program on them in LiteSVM and requires `mb_engine::amm` to match it.

## Provenance

- Read 2026-12-07 12:32 UTC (`fetched_unix` 1796646732, the harness's clock), every
  account at slot **478587872**, through Helius mainnet RPC.
- Accounts: `getMultipleAccounts` (base64, commitment `confirmed`), pools and vaults in
  the same call so they share a slot.
- Programs: `getMultipleAccounts` on the program accounts for their ProgramData
  addresses, then `getAccountInfo` on each ProgramData account. The `.so` file is the
  account data less its 45-byte header (tag, deploy slot, upgrade authority), trimmed
  to the ELF image's own length (the account is allocated larger). `accounts.json`
  records each binary's BLAKE3 hash; the harness refuses a binary that doesn't match.
- Four RPC calls in all.

| File | Program | ProgramData | Deployed at slot |
|---|---|---|---|
| `pump_amm.so` | PumpSwap `pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA` | `6naEzKeUuFh1Jeeu51NXQgr5qkXgXtc9WKNct4xynVJc` | 477469907 |
| `pump_fees.so` | Pump Fees `pfeeUxB6jkeY1Hxd7CsFCAjcbHA9rWtchMGdZ6VojVZ` | `75Uu23mqWBb8LM8vDppqC1mQAnCcBuLXhVaDezVMQLRw` | 471854409 |

## Accounts (`accounts.json`)

Shared:

| Account | Address |
|---|---|
| PumpSwap `GlobalConfig` | `ADyA8hdefvWN2dbGGWFotbzWxrAvLW83WG6QCVXvJKqw` |
| Pump Fees `FeeConfig` for PumpSwap | `5PHirr8joyTMp9JMm6nW7hNDVyEYdkzDqazxPD7RaTjx` |
| `global_volume_accumulator` | `C2aFPdENg4A2HQsmrd5rTw5TaYBX5Ku887cWjbFKtZpw` |
| Wrapped SOL mint | `So11111111111111111111111111111111111111112` |
| Protocol fee recipient (`protocol_fee_recipients[0]`) | `2aSWZ3QXsNLVVBr1UB1HxSw7sqMRR2pv2qa5ohsTi5Gp` |
| its wSOL account | `CsDLPvWtEm5hZHVzPwxsZaurz19Lu4aGWo6twx65tZ1r` |
| Buyback fee recipient (`buyback_fee_recipients[0]`) | `5YxQFdt3Tr9zJLvkFccqXVUwhdTWJQc1fFg2YPbxvxeD` |
| its wSOL account | `HjQjngTDqoHE6aaGhUqfz9aQ7WZcBRjy5xB8PScLSr8i` |

Pool 1, ordinary: the example pool in PumpSwap's own docs. Canonical (created by the
Pump pool authority, so market-cap fee tiers apply), a coin creator, SPL Token base
mint, and 955,563 lamports of creator fees left in the vault by v2 trades (so its
virtual quote reserves are −955,563).

| Account | Address |
|---|---|
| Pool | `GseMAnNDvntR5uFePZ51yZBXzNSn7GdFPkfHwfr6d77J` |
| Base mint | `7LSsEoJGhLeZzGvDofTdNg7M3JttxQqGWNLo6vWMpump` |
| Base vault | `5jMpkf4JF4noHftLgNKyPNh6roVfPSGSjuEk3U4eLKRa` |
| Quote vault | `43DVcZR4kQFjh4Xm2i3DcneRxNjZp7HMud8yDrJWrDr8` |
| Coin creator vault (wSOL) | `3E6RtRCxo7Yz64zi8aSmC9DtNKcaMp5rFUcBnJKsc2fg` |

Pool 2, boosted: Jellykit / SOL, the pool the brain's other fixtures use. Canonical, a
coin creator, a Token-2022 base mint, positive virtual quote reserves (boost) and fee
buckets in the vault.

| Account | Address |
|---|---|
| Pool | `uGJxymSRLaYrFMk2PKM4x9Q2oCFmYt3cKaQDvtcjwBU` |
| Base mint (Token-2022) | `As3rxG4S3zAfWiKfxdJmZNP2YERkif94yio9MZ7Jpump` |
| Base vault | `FXrwfaB8npGWmqSjoyKdEJ3A8GpVDmcmHCssjyDJRYiw` |
| Quote vault | `FJ1UkfF8S5nfhqG8E9gG9pZ3eXmKqx3y81AyVVvgTn7Q` |
| Coin creator vault (wSOL) | `CJAyuXDhday8i9LZrhWxxP9uFdLGojBhNrNT2zGsCDZF` |

Asked for and absent on mainnet (`missing`): each pool's `pool_v2` PDA
(`4Jjna3h73QbgmdqwnV5NJxjCidKWB7Q26jeuj9jtFetC`, `9poonDgR9UwMxeCiM2vD2EFwCbAQYi6cas74UgFL4h7T`;
swaps run with it absent, as on mainnet) and each coin creator vault authority
(`4LFFCuf82nwijjNjbu8enNmfVa5hqBxBctgnuJ7ZNNMS`, `FSEufopBCrZQJrRjnpVaAgf6qtpUpqC2iw6LWrtmfqzx`;
an unfunded PDA). The trader's accounts and `user_volume_accumulator` are created in
LiteSVM. The SPL Token, Token-2022 and associated token programs are LiteSVM's own
builds.

## Regenerating

```sh
HELIUS_API_KEY=<key> \
  cargo run -p mb-venue-check --example fetch_pumpswap_fixtures [POOL...]
```

The key is read from the environment and never printed. Mayhem-mode and cashback pools
are refused (their remaining accounts differ). After a refresh: update this file, check
the expected numbers in `crates/engine/src/amm.rs` (`buys_match_the_program`, which
records the program's results on these accounts) and run `cargo test -p mb-venue-check`.
A new program version that changes the math fails the tests, which is the point.
