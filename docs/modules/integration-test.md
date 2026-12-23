# Integration Test

**Source:** `integration-test/`

## Purpose

A non-contract test crate that wires the real built WASM of factory, vault and strategies (hodl, fixed APR, Blend) together and exercises them end to end, including resource-budget ceilings for many-asset and many-strategy vaults. It is the only place the whole protocol runs as a unit.

## Gotchas & invariants

- **`cargo test` here fails without a prior workspace build.** Factory, vault, Blend, hodl and fixed-APR clients come from `contractimport!` of `target/wasm32v1-none/release/*.optimized.wasm`. Run `make build` at the repo root first (or `make test`, which chains build then test). The crate's own `make build` only prints "No need to build integration tests".
- Blend (comet, backstop, emitter, pool factory, pool) and Soroswap (factory, router, pair) come from vendored WASMs, so the Blend fixture `create_vault_one_blend_strategy` is slow to stand up.
- `factory`, `vault` and `hodl_strategy` are also Cargo path dependencies, alongside the WASM imports. Tests run against the imported WASM, so a source change is not tested until the WASM is rebuilt.
- **`IntegrationTest::setup()` resets the budget to unlimited.** A test that measures cost must re-arm the budget itself, as `test/limits/` does with `check_limits`.
- `test/limits/rebalance.rs` is dead code: `mod rebalance;` is commented out in `test/limits/mod.rs`.
- Test modules are gated with `#[allow(unused)]`, not `#[cfg(test)]`, and `lib.rs` sets `#![allow(clippy::all)]`, so lints catch little here.
- `EnvTestUtils` hardcodes `protocol_version: 22` in `jump`, `jump_time` and `set_default_info`; update all three when moving past protocol 22. `jump` assumes 5 seconds per ledger.
- `wasms/defindex_vault_ae3409a4.wasm` is the vault deployed on mainnet (`defindex_vault` in `public/mainnet.contracts.json`). `test/strategy_management.rs` upgrades from it.
- Fixture struct names carry a typo (`VaultOneAseetHodlStrategy`, `VaultOneAseetFixedStrategy`); match it when importing.

## Contracts with other modules

- Relies on the exact WASM filenames produced by each crate's Cargo package name; renaming a package breaks the imports.
- Mirrors the vault's `MINIMUM_LIQUIDITY` (1000) as a local constant; keep them in sync if the vault's changes.

## Testing

- `make -C integration-test test` or `cargo test -p integration-test` after a workspace build.
- Not covered here: the Soroswap and Xycloans prototypes, vault rebalance swaps (`vault/src/test/vault/router.rs`) and upgrade authorization (`vault/src/test/vault/upgrade.rs`).
