# Strategy Core

**Source:** `strategies/core/`

## Purpose

The published interface between DeFindex vaults and every strategy, including strategies in other repositories: `DeFindexStrategyTrait` (which generates `DeFindexStrategyClient`), the shared `StrategyError` enum, and the deposit/harvest/withdraw event publishers. It is published to crates.io as `defindex-strategy-core`, so a breaking change here breaks external strategies and the vault together.

## Gotchas & invariants

- **The return-value contract is the main integration risk.** `deposit` and `withdraw` must return `from`'s post-operation balance in underlying, not the amount moved. The vault's `invest_in_strategy` computes `gains_or_losses = returned - prev_balance - amount`; a strategy returning the delta books a fake loss on every deposit.
- **`balance` must be in underlying units**, not strategy shares. The vault sums strategy balances straight into total managed funds with no conversion.
- **`init_args` is positional and untyped.** The trait has no schema or length check; each strategy defines its own order, and a mismatch is a runtime `into_val`/`expect` panic at deploy, not a compile error.
- **`asset()` must return the underlying token.** The vault constructor rejects a strategy whose `asset()` differs from the asset it is mounted under.
- **Event topics are `(strategy_name: String, symbol)`**, not a fixed contract prefix. Indexers key on the name each strategy passes in.
- **The published 0.3.0 emits a different event shape:** topics `("deposit_event" | "withdraw_event" | "harvest_event", strategy_name)`, through `#[contractevent]`. Its source is only in the crates.io tarball, not in this repo. Strategies in other repos build on it while the ones here use the local shape, so an indexer must decode both.
- **`price_per_share` in `HarvestEvent` is a hint**, optionally scaled by `SCALAR_12`. Blend passes a real value; hodl and fixed_apr pass `0`.
- **Blend-specific error codes (451-455) live in the shared enum**, so external strategies inherit codes they never raise. Codes 401+ overlap with `FactoryError`; disambiguate by the emitting contract.
- **Bumping the version is a publish event.** The crate is `publish = true` with its own version, independent of the workspace version. In-repo consumers use the workspace path dependency, so a version bump alone does not change them.
- **`strategies/core/README.md` is out of date**: its `harvest` example omits the required `data: Option<Bytes>` parameter, and its `emit_deposit` example passes `String::from("...")` where the function takes a `soroban_sdk::String` (`String::from_str(&e, ...)`). Fix it before pointing an external author at it.

## Contracts with other modules

- **Vault** generates its strategy client from this trait; any signature change requires rebuilding the vault and every strategy.
- **External strategy authors** consume the crates.io release. `skills/building-defindex-strategies/` documents the vault's strategy-facing behavior for them; update it when that behavior changes.

## Testing

- No tests in this crate; it is exercised through the strategy crates and `integration-test/`. There is no `Makefile`: `strategies/Makefile` excludes `core` from the per-strategy build loop because it is a library, not a contract.
