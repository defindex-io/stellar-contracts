# Reference Strategies

**Source:** `strategies/hodl/`, `strategies/unsafe_hodl/`, `strategies/fixed_apr/`, `strategies/soroswap/`, `strategies/xycloans/`

## Purpose

Five non-production `DeFindexStrategyTrait` implementations. Hodl, UnsafeHodl and Fixed APR are test fixtures for the vault and integration suites. Soroswap and Xycloans are unfinished prototypes with no tests. None appears in `public/mainnet.contracts.json`; none should hold real money. The production strategy is in [`blend-strategy.md`](blend-strategy.md).

## Gotchas & invariants

- **UnsafeHodl is deliberately broken.** Its `lib.rs` matches Hodl's, but `spend_balance` has the insufficient-balance check commented out, so `withdraw` can drive a tracked balance negative. It is the adversarial fixture for vault tests. Never deploy it. It emits events as `"HodlStrategy"` and its contract type is `HodlStrategy`, so an indexer cannot tell it from Hodl.
- **`harvest` is unauthenticated** on all five (only Blend gates it on a keeper). On Fixed APR anyone can settle another account's yield into principal.
- **Hodl** ignores `init_args` (deploy with an empty vector), never accrues, and its `harvest` emits a zero-amount event.
- **Fixed APR**: `init_args[0]` is `apr_bps: u32`. Yield is `balance * apr_bps * seconds / (31_536_000 * 10_000)`. `deposit` settles pending yield first; `withdraw` does not. `balance` returns principal only, excluding unharvested yield. `DataKey::Initialized` is declared but unused.
- **Soroswap adapter cannot be mounted in a vault.** `asset()` returns the Soroswap router address, so the vault constructor rejects it. It also hardcodes testnet token and pair addresses in the binary and prices LP positions from spot reserves.
- **Xycloans adapter breaks the trait contract.** `deposit` returns `0` instead of the caller's balance, and `withdraw` ignores `amount` and unwinds the whole position. `balance` prices through a spot Soroswap quote, manipulable in the same transaction. `init_args`: `[0] soroswap_router`, `[1] soroswap_factory`, `[2] xycloans_pool`, `[3] pool_token`, `[4] token_in`.
- **WASM filename follows the Cargo package name**, not the directory: `soroswap/` builds `soroswap_strategy.optimized.wasm` and `xycloans/` builds `xycloans_adapter.optimized.wasm`. The deploy tooling looks for `soroswap_adapter.optimized.wasm` (`CONTRACT_REL_PATH` in `src/utils/contract.ts`, used by `src/deploy_adapter.ts`), so that deploy path cannot find the file.
- **`strategies/Makefile` builds every subdirectory except `core` and `external_wasms`**, so a compile break in a prototype blocks `make build` for the whole workspace.

## Contracts with other modules

- **Vault tests** `contractimport!` the built hodl, unsafe_hodl and fixed_apr WASMs; **factory tests** import hodl; **integration-test** uses hodl (path dependency and WASM) and fixed_apr (WASM). Renaming a package renames its WASM and breaks those imports.
- **Deploy tooling** knows only `blend`, `hodl` and `fixed_apr` (`Strategies` enum in `src/utils/deploy_tools.ts`).

## Testing

- `make -C strategies/<name> test`, or `make -C strategies test` for all. Hodl, UnsafeHodl and Fixed APR test in-process with `e.register` and need no prior workspace build. Soroswap and Xycloans have no tests.
