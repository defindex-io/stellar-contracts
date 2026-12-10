# Factory

**Source:** `factory/`

## Purpose

`DeFindexFactory` deploys vaults from a pinned vault WASM hash, stamps each with the protocol fee receiver and rate, and keeps an index of every vault it deployed. A change to the vault constructor or to the salt scheme breaks vault deployment or address derivation.

## Gotchas & invariants

- **Vault creation is permissionless.** `create_defindex_vault` has no auth check. Anyone can deploy a vault that carries the DeFindex protocol receiver and rate, so the factory's vault list is unfiltered; a listed vault is not necessarily operated by the team.
- **Fee and receiver are copied at deploy time.** `create_vault_internal` passes them into the vault constructor, and the vault has no setter. `set_defindex_fee` / `set_defindex_receiver` affect only vaults deployed afterwards.
- **Deterministic addresses.** `create_contract` salts `deploy_v2` with the big-endian `total_vaults` copied into the first bytes of a zeroed 32-byte array. A vault address is a function of (factory address, vault index); the counter must never be rolled back or a deploy would collide.
- **`create_defindex_vault_deposit`** requires `caller` auth, returns `AssetLengthMismatch` when `assets.len() != amounts.len()`, and seeds the vault through `perform_initial_deposit` with all-zero `amounts_min` and `invest = false`: no slippage protection on the seed deposit.
- **The vault WASM hash is not verified.** `set_vault_wasm_hash` accepts any 32 bytes; a wrong hash makes every later create fail at deploy time.
- **Uninitialized reads**: `FeeRate`, `Admin`, `DeFindexWasmHash` return `NotInitialized`; `get_total_vaults` defaults to 0. `get_vault_by_index` returns `IndexDoesNotExist` when unset.
- **The `create` event has no vault address.** `CreateDeFindexEvent` carries `roles`, `vault_fee` and `assets` only. Consumers read the transaction return value or `get_vault_by_index(total_vaults - 1)`.
- **Admin handoff is single-step** (`set_new_admin`).
- **`FactoryError` codes overlap** with `StrategyError` (both use 401). Disambiguate by the emitting contract.
- **`factory/Makefile` is stale.** Its prerequisite rule for the vault WASM runs `$(MAKE) -C ../defindex build`, a directory that does not exist; build from the repo root (`make build`) or `make -C vault build` first. Its `clean` target deletes the vault WASM instead of running `cargo clean`.
- `defindex-strategy-core` is declared in `factory/Cargo.toml` but nothing in `factory/src` imports it.

## Contracts with other modules

- **Vault**: `create_vault_internal` pushes eight constructor args into an untyped `Vec<Val>` in this order: assets, roles, vault_fee, defindex_receiver, defindex_fee, soroswap_router, name_symbol, upgradable. It must match `DeFindexVault::__constructor` exactly; a mismatch fails only at deploy time.
- **Vault deposit**: `perform_initial_deposit` invokes the vault's `deposit` by symbol with `(amounts, amounts_min, caller, invest)`; changing that signature breaks this path silently at compile time.
- **Deploy tooling** (`src/deploy_vault.ts`) calls `create_defindex_vault`; deployed factory addresses are recorded in `public/<network>.contracts.json`.

## Testing

- `make -C factory test` builds first. Tests `contractimport!` the built vault and hodl-strategy WASMs, so a workspace `make build` must have run.
