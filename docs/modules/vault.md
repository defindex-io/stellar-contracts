# Vault

**Source:** `vault/`

## Purpose

`DeFindexVault` is a SEP-41 share token that custodies one or more underlying assets, routes them into `DeFindexStrategyTrait` strategies, tracks per-strategy gains and losses in `Report`s, and splits performance fees between the vault fee receiver and the DeFindex protocol receiver. Changing share math, report math, the role model or event shapes changes on-chain behavior for every deployed vault and for every off-chain consumer that decodes its events.

## Gotchas & invariants

### Reads that write

- `get_asset_amounts_per_shares`, `deposit` and `withdraw` call `fetch_total_managed_funds(&e, true)`, which refreshes reports and locks fees. Only the public `fetch_total_managed_funds()` uses `lock_fees = false`. Simulating the mutating reads is safe; submitting them changes state.
- `report()` is not read-only either: it writes refreshed reports to storage. It does not lock fees.
- `fetch_strategy_invested_funds` always subtracts `locked_fee` from the raw strategy balance and returns `WrongLockedFees` if the locked amount exceeds it. The boolean only decides whether new fees are locked first.

### Shares and deposits

- First deposit mints `MINIMUM_LIQUIDITY` (1000) shares to the vault itself and subtracts them from the depositor (`mint_shares`). The first depositor must mint strictly more than 1000 shares or the call panics with `InsufficientAmount`. Total supply never returns to zero afterwards.
- Single-asset shares are `total_supply * amount / total_amount`. Multi-asset: the first deposit mints the plain sum of `amounts_desired`; later deposits go through `calculate_deposit_amounts_and_shares_to_mint`, which tries each asset as the ratio anchor and returns `NoOptimalAmounts` if none satisfies every desired/min bound.
- `deposit(invest = true)` leaves funds idle on a fresh vault. `generate_investment_allocations` skips any asset whose current `invested_amount` is 0, and splits the rest proportionally to existing strategy allocations (remainder to the last strategy, paused strategies get `None`). The first investment must be a manager `rebalance` with `Instruction::Invest`.

### Withdrawals

- `withdraw` burns shares (`internal_burn`) before paying out. A failed unwind reverts the transaction; any change that swallows an unwind error would burn shares for nothing.
- `min_amounts_out` is checked against the pro-rata `requested_withdrawal_amount`, computed before unwinding, not against what strategies actually deliver.
- `unwind_from_strategy` uses `try_withdraw` and collapses every failure into `StrategyWithdrawError`; the strategy's own error is not surfaced.

### Fees and reports

- `Report::report` treats `prev_balance == 0` as a first report: the current balance becomes the baseline and no gain is booked. That is why `rescue` writes a fully zeroed report instead of deleting the key. A missing report reads back as all zeros.
- `Report::lock_fee` returns early when `gains_or_losses <= 0`, so losses stay booked and must be earned back before new fees accrue. Only `release_fees` (Manager) reduces `locked_fee`, moving it back into `gains_or_losses`.
- The protocol rate is a share of the vault fee, not a charge on top: `distribute_strategy_fees` pays `locked_fee * defindex_rate / 10_000` to the protocol receiver and the remainder to the vault fee receiver, then resets `prev_balance` to the post-unwind strategy balance.
- `lock_fees(Some(bps))` rewrites `VaultFee` before locking, so the new rate applies to gains already accrued but not yet locked.
- `rebalance` ordering is not uniform: `Unwind` distributes fees before unwinding, `Invest` distributes after investing.
- `invest_in_strategy` sets `gains_or_losses = returned_balance - prev_balance - amount`. A strategy that returns anything other than its post-deposit balance corrupts accounting (see [`strategy-core.md`](strategy-core.md)).

### Roles and auth

- `require_any_role` requires `caller` to *be* one of the role holders, then calls `require_auth` on it; a mismatch panics with `Unauthorized` instead of returning an error.
- `set_fee_receiver` accepts Manager or the current VaultFeeReceiver. `set_emergency_manager` and `set_rebalance_manager` are Manager-only. The doc comments in `interface.rs` for `set_fee_receiver` and `set_emergency_manager` say "manager or emergency manager"; the code is authoritative.
- Role handoff is single-step. `ManagerNotInQueue`, `SetManagerBeforeTime` and `QueueEmpty` exist in `ContractError` but no queue is implemented.

### Strategy management

- `add_strategy` and `remove_strategy` are Manager-only. Adding needs a strategy listed in the [registry](strategies-registry.md), a balance of exactly 0 and fewer than `MAX_STRATEGIES` in the asset (`WrongStrategiesLength`). The constructor does not check that maximum.
- **The last strategy in the list has to hold funds** when two or more others do: `withdraw` and `deposit(invest = true)` give it the rounding remainder, and a withdrawal reverts if it cannot pay it. That is why `add_strategy` inserts at the front. After emptying the last strategy, remove it.
- `remove_strategy` needs a balance of 0 and a stored report with `prev_balance` and `gains_or_losses` at 0, which is how `rescue` leaves it when it moves funds. It deletes the report.
- `STRATEGIES_REGISTRY` is a compile-time address: `make build` is for mainnet and `make build FEATURES=testnet` for testnet. The zero address means not deployed yet, and `add_strategy` fails.
- `ContractError` is full: `contracterror` takes at most 50 variants.

### Fixed at construction

- Assets, protocol fee receiver and rate, Soroswap router and `Upgradable` are written only by `__constructor`; there is no setter.
- `is_upgradable` defaults to `true` when the key is absent; `upgrade` returns `NotUpgradable` when it is false.
- The constructor checks each strategy's `asset()` against its asset and fails with `StrategyDoesNotSupportAsset`. Token decimals are hardcoded to 7.
- `get_defindex_protocol_fee_rate`, `get_vault_fee` and `get_soroswap_router` `.unwrap()`, so they panic on missing keys instead of returning `NotInitialized`.
- `DataKey::Factory` is declared but never read or written.

### Swaps and errors

- Rebalance swaps refuse tokens that are not vault assets (`UnsupportedAsset`). The exact-out path prices locally with `soroswap_library::get_amount_in` and rejects with `ExcessiveInputAmount`.
- `From<SoroswapLibraryError>` maps only `SortIdenticalTokens`; every other variant hits a bare `panic!`.
- Error codes overlap with other contracts (`StrategyError` and `FactoryError` both use 401). Disambiguate by the emitting contract.

## Contracts with other modules

- **Factory** builds the vault constructor args positionally in an untyped `Vec<Val>` (`create_vault_internal`). Any change to `__constructor`'s parameter order or types must change the factory in the same commit; a mismatch fails only at deploy time.
- **Strategies** are called through `DeFindexStrategyClient` (`asset`, `balance`, `deposit`, `try_withdraw`). The vault trusts `deposit`/`withdraw` return values as balances and sums `balance()` directly in underlying units.
- **Indexers**: every event publishes under `("DeFindexVault", <symbol>)`. All five rebalance variants share the single `rebalance` topic and carry a `rebalance_method` symbol (`unwind`, `invest`, `SwapEIn`, `SwapEOut`, `Zapper`) in the payload; discriminate on the payload. `Instruction::Zapper` is commented out, so `ZapperEvent` is never emitted.
- **`common`** supplies `AssetStrategySet`; its `Strategy.paused` flag is mutated in place by `pause_strategy`/`unpause_strategy`.

## Testing

- `make -C vault test` builds first. The build is mandatory: tests `contractimport!` the optimized WASM of the vault and of the hodl, unsafe_hodl and fixed_apr strategies from `target/wasm32v1-none/release/`. Soroswap factory, router and pair come from the vendored `soroswap/` WASMs.
- `unsafe_hodl` is the adversarial-strategy fixture used to check the vault does not trust strategy balances.
