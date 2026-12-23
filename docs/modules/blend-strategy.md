# Blend Strategy

**Source:** `strategies/blend/`

## Purpose

The production strategy. It supplies one underlying asset to one Blend V2 pool, tracks each caller's position in strategy shares backed by Blend bTokens, and auto-compounds BLND emissions by swapping them to the underlying through Soroswap. Every mainnet strategy address in `public/mainnet.contracts.json` is an instance of this contract. Its share math is where rounding and inflation attacks land.

## Gotchas & invariants

### Accounting

- Three layers: underlying ↔ bTokens (via the pool's `b_rate`) ↔ strategy shares (via `total_shares` / `total_b_tokens`). Interest accrues as `b_rate` rises; reinvested BLND proceeds are added to `total_b_tokens` without minting shares (`reserves::harvest`), which is how yield reaches existing shareholders.
- `get_strategy_reserve_updated` refreshes `b_rate` from the pool but does not persist it. Reserves are written back only in `reserves::deposit`, `reserves::withdraw` and `reserves::harvest`, which keeps `balance()` a pure read.
- Rounding always favors the strategy. `calculate_optimal_deposit_amount` goes underlying→bTokens floor→shares floor, then back to bTokens ceil and underlying ceil, so no share is minted without backing; the unused remainder of the deposit is transferred back to the caller. `calculate_optimal_withdraw_amount` mirrors it (ceil, ceil, floor, floor). Re-run the `inflation_attack` and `rounding_attack` tests after touching `reserves.rs` or `utils.rs`.
- First deposit: when `total_shares == 0`, the minted shares go into `total_shares` but the depositor is credited `minted - 1000`. The 1000 shares are permanently unowned (anti-inflation buffer), and a first deposit minting 1000 shares or fewer fails with `InvalidSharesMinted`. Deploy scripts bootstrap each new strategy with a deposit for this reason.
- Deposit and withdraw events report the optimal amount actually moved, not the requested amount.

### Harvest

- `harvest` is the only role-gated entrypoint: it requires `keeper.require_auth()` and `from == keeper` (`NotAuthorized` otherwise). `set_keeper` requires the current keeper's auth.
- **No slippage protection by default.** `data = None` or empty means `amount_out_min = 0`, and the swap deadline is `now + 1` second. Keepers must pass a 16-byte big-endian `i128`; an unprotected harvest can be sandwiched, taking yield from every depositor.
- Non-empty `data` of any length other than 16 bytes panics in `copy_into_slice`.
- `perform_reinvest` swaps the contract's whole BLND balance when it reaches `reward_threshold`; below it, harvest is a no-op after the claim. BLND sent to the contract by anyone is folded into reserves on the next harvest.
- Only `harvest` calls the pool's `claim`; `deposit`, `withdraw` and `balance` never do, so a claim failure on the pool side blocks harvest only.

### Fixed at construction

- `init_args` order is positional: `[0] blend_pool`, `[1] blend_token`, `[2] soroswap_router`, `[3] reward_threshold: i128` (must be positive), `[4] keeper`. Missing entries `expect`-panic.
- `reserve_id` is read from the pool's `get_reserve(asset)` once, and `claim_ids = [reserve_id * 2 + 1]` (bToken emissions only; dToken emissions are never claimed, correct for supply-only). If the pool reindexes reserves, harvest claims the wrong emissions. No setter exists for `reserve_id`, `claim_ids`, `reward_threshold`, asset, pool or router: one contract per (asset, pool) pair.

### Storage

- `set_vault_shares` writes `VaultPos(Address)` without bumping its TTL; only `get_vault_shares` bumps it, and only when the entry exists. A brand-new position therefore keeps the network's default persistent TTL until a later `deposit`, `withdraw` or `balance` reads it.

## Contracts with other modules

- **Vault**: implements `DeFindexStrategyTrait`; `deposit`/`withdraw` return the caller's post-operation balance in underlying, as the vault's report math requires.
- **Blend V2 pool**: client generated from the vendored `strategies/external_wasms/blend/pool.wasm` (provenance in that folder's README). Calls `get_reserve`, `get_positions`, `submit`, `claim`. Supply pre-authorizes exactly one underlying `transfer` to the pool.
- **Soroswap router**: invoked by symbol (`router_pair_for`, `swap_exact_tokens_for_tokens`) with a single pre-authorized transfer to the pair; failures map to `SoroswapPairError` / `InternalSwapError`.
- **Deploy tooling**: `deploy-blend` takes `reward_threshold` from `blend_deploy_config.json`, `deploy-strategies` always uses 40, and `bash/deploy-blend-strategy.sh` takes it as an argument. See [`deploy-tooling.md`](deploy-tooling.md).

## Testing

- `make -C strategies/blend test`. Tests stand up a full local Blend deployment (comet, backstop, emitter, pool factory, pool) and a Soroswap AMM from vendored WASMs, so they do not need a prior workspace build.
