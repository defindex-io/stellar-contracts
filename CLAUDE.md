# stellar-contracts

The DeFindex V1 protocol on Stellar: the vault, the factory that deploys vaults, the strategy interface and the
Blend strategy. Live on mainnet with user funds. Only `strategies/blend` is for production; the others are test
fixtures and unfinished prototypes. Never deploy one (`unsafe_hodl` is broken on purpose). This repo is public.

## Build and test

Needs the `wasm32v1-none` Rust target and the `stellar` CLI. There is no CI: run the tests before pushing.

- `make build`: every contract to optimized WASM, in the order the tests need. Run it once before any test.
- `make test`: builds, then runs every Rust suite.
- One file (`vault/src/test/vault/rescue.rs`):
  `make -C vault build && cargo test -p defindex-vault vault::rescue`

**The vault and integration tests run the built WASM in `target/`, not your source.** Rebuild the contract you
changed first, or `cargo test` tests the old code. The factory tests load the vault and hodl the same way.

**The root and `strategies/` Makefiles exit 0 even when a step fails.** Read the output, or run
`make -C <crate> test`, which returns the real status.

`make fmt` only checks, and `main` does not pass it. Don't reformat files you are not changing.

## TypeScript scripts (`src/`)

- **`yarn test` is not a test suite.** Like the deploy scripts, it works on the network given as first argument,
  signs with keys from `.env` and asks nothing before sending. With `mainnet`, that is real money.
- Only `yarn deploy-factory` still works. The other deploy scripts and `yarn test` stop at import, because
  `src/constants.ts` reads token, router and pool addresses that are not in `public/`.
- `yarn build` and the README's docker and `apps/contracts/` steps don't work here. Use `make build`.
- `npx tsc --noEmit` is the offline check. `dist/` and `node_modules/` are not gitignored: never commit them.

## Deploy

By hand; merging deploys nothing. `bash/deploy-blend-strategy.sh` **sends a mainnet transaction** after a y/N
prompt, and deploys the WASM hash pinned in the script, not your build.

- `public/{mainnet,testnet}.contracts.json` is the address record. Update it by hand after a deploy.
- `defindex-api` (factory address), `landing` and the .NET SDK (strategy lists) still download that file from the
  archived `paltalabs/defindex` repo, so an edit here does not reach them.
- A local build may not match the deployed WASM. Compare it with `hashes` in that file.

## Changes that break other repos

- **Vault or factory events:** `stellar-indexer` decodes them, and `defindex-api` reads its tables.
- **Vault Manager functions:** `stellar-apy-stabilizer` calls them by name, so a rename fails only at runtime.
- **The vault constructor:** the factory passes its arguments by position, untyped. Change both together.
- **`strategies/core`:** published as `defindex-strategy-core`, which strategies in other repos implement. Don't
  publish from this source: it says 0.2.0 but differs from the published 0.2.0, and crates.io is already at
  0.3.0, whose event code is not here.
- **How the vault treats strategies:** update `skills/building-defindex-strategies/`, the guide for outside authors.

## Module docs

`docs/modules/README.md` routes each source path to one doc. Read only the doc of the module you change.
They hold what the code can't tell you: quirks, invariants, contracts with other modules. When your
change alters one of those, rewrite that line in the same change. No file maps, changelogs or dates,
150 lines max per doc, and never business or private information (partner terms, prices, people, deals).
