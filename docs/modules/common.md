# Common

**Source:** `common/`

## Purpose

A small `no_std` crate with the contract types the vault and factory must agree on (`Strategy`, `AssetStrategySet`) and the `StringExtensions::concat` helper. `AssetStrategySet` is the shape of the vault's constructor argument and of the factory's `create` event, so a field change is a wire-format break for both contracts and every off-chain decoder.

## Gotchas & invariants

- **Vault names longer than 20 bytes abort the vault constructor.** The vault builds its token name as `"DeFindex-Vault-"` (15 bytes) `.concat(name)`. `concat` caps the combined length at 35 and calls `String::copy_into_slice` into a slice of the capped length; soroban-sdk panics when the slice and string lengths differ, so an over-long name panics instead of truncating. Nothing upstream validates the length. Keep vault names at 20 bytes or less.
- `Strategy.name` is free-form and never validated; the vault stores it for display only.
- `Strategy.paused` is mutated in place by the vault's `pause_strategy` / `unpause_strategy`.
- `publish = false`: external strategy authors cannot depend on this crate; only `defindex-strategy-core` is published.
- Generated clients re-export `AssetStrategySet` under aliases (for example `VaultAssetStrategySet` in `integration-test/src/vault.rs`). Same type.

## Testing

- No tests in this crate. `concat` is exercised only indirectly by vault initialization tests, which use short names.
