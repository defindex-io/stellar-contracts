# DeFindex Contracts

> This repository was moved out of the [paltalabs/defindex](https://github.com/paltalabs/defindex) monorepo into its own repository for better maintainability and separation of concerns.

## Requirements

- Rust 1.85.0, the version that compiled the contracts on mainnet, with its WASM target:
  ```bash
  rustup toolchain install 1.85.0 --target wasm32v1-none
  export RUSTUP_TOOLCHAIN=1.85.0
  ```
- The [Stellar CLI](https://developers.stellar.org/docs/tools/cli) and `make`.
- For the TypeScript scripts, Node 22.18 or newer and yarn.

## Build and test the contracts

```bash
make build    # every contract, in the order they depend on each other
cargo test    # all the Rust tests. They load the WASM, so build first.
```

To work on one contract, run `make build` in its folder and `cargo test -p <crate>`.

## Test on testnet

```bash
yarn install
yarn setup-testnet testnet    # accounts, USDC, factory and strategies. Only once.
yarn test testnet -a
```

[`src/README.md`](src/README.md) says what each test and each script does.

## Deploy

On mainnet every script only simulates unless you add `--send`. Deployments are written to
`.soroban/<network>.contracts.json`, which is not checked in.

```bash
# 1. The factory, only once per network
yarn deploy-factory <network>

# 2. A Blend strategy. First add it to src/strategies/blend_deploy_config.json.
yarn deploy-blend <network> <asset|all> [pool name]

# 3. A vault over it. The strategy is an address or a key of the address book.
yarn deploy-vault <network> <asset> <strategy>

# 4. Publish the new addresses, and review the change
yarn publish-addresses <network>
git diff public/
```

The deployer needs 35 XLM and a trustline and a little of each asset, for the first deposit that
`deploy-blend` makes. Assets and strategies of a vault can never be changed after creating it.

### `configs.json`

| Field | Description |
|---|---|
| `defindex_factory_admin` | Can change the factory's fee and receiver |
| `defindex_fee`, `defindex_fee_receiver` | DeFindex's share of the vault fee, in basis points, and who receives it. Used by `deploy-factory`. |
| `vault_fee`, `vault_fee_receiver` | Fee over the yield of new vaults, in basis points, and who receives it |
| `vault_manager` | Can change every role, rebalance, and upgrade the vault |
| `vault_emergency_manager` | Can rescue and pause strategies |
| `vault_rebalance_manager` | Can move funds between strategies |
| `vault_name`, `vault_symbol` | Name and symbol of the vault's share token |
| `blend_keeper` | Who may harvest the strategies of `deploy-strategies`, unless `.env` has a keeper |
| `external` | Contracts of others: tokens, Blend pools and the Soroswap router |

### `src/strategies/blend_deploy_config.json`

| Field | Description |
|---|---|
| `name`, `blend_pool_name` | Name the strategy: `<asset>_blend_<name>_<pool>_strategy` |
| `asset`, `asset_symbol` | Token the strategy manages |
| `blend_pool_address` | Blend pool where it is deposited |
| `keeper` | Who may harvest it |
| `reward_threshold` | BLND, in stroops, below which a harvest does nothing |

## Generate Docs
```bash
cargo doc --package defindex-strategy-core --package defindex-factory --package defindex-vault --no-deps
```
The result is in `target/doc/`.

## Scout Audit
```bash
cd factory
cargo scout-audit
```