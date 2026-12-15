# Swig program fixture

The Swig smart-wallet program (`swigypWHEksbC64pWKwah1WTeh9JXwx8H1rJHLdbQMB`) as mainnet runs
it. `tests/onchain.rs` loads it into LiteSVM beside the PumpSwap fixtures from
`crates/venue-check/fixtures/pumpswap/`.

## Provenance

- Read 2026-12-07 17:21 UTC through Helius mainnet RPC (`program.json` has the slots and
  Unix time): `getAccountInfo` on the program account for its ProgramData address, then
  `getAccountInfo` on ProgramData `Bb6gN8CtkMXf7cfXKnWysmdBg5B8EZfP5kus5TsyH5Es`. Two RPC
  calls.
- `swig.so` is the ProgramData less its 45-byte header, trimmed to the ELF image. The test
  refuses a binary whose BLAKE3 doesn't match `program.json`.
- **Deployed at slot 478,660,419, about an hour before it was read.** Its executable hash
  (SHA-256 with trailing zeros removed, as `solana-verify` computes it) is
  `9c882628e3e5846a91015e4574aa3d2d833fa15423615281ce692a45338b0dba`. That is not the hash of
  Swig's latest published, OtterSec-verified release (`upgrade-11-c64127837995`, source
  c64127837995818ef5d1e161bbc367391a1b5765, hash `067f0e9f…d27f`), and OtterSec's status page
  reported the on-chain program as not verified when this was read. So mainnet runs a newer
  build whose source was not yet published. The instruction and account layouts this crate
  uses are from c64127837995, and every test passes on the deployed binary.

## Regenerating

```sh
HELIUS_API_KEY=<key> \
  cargo run -p mb-swig --example fetch_swig_program
```

The key is read from the environment and never printed. The fetch says whether the binary
matches the verified release's hash. After a refresh, update this file and run
`cargo test -p mb-swig`: a program change that breaks the layouts fails the tests.
