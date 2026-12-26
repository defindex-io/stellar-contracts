# Strategies registry

**Source:** `strategies_registry/`

## Purpose

The list of strategies that vaults can add with `add_strategy`. One instance per network, with one owner.

## Gotchas & invariants

- Vaults only read it when they add a strategy. `unregister` stops new additions; vaults that already have the strategy keep it.
- A listing is for an address. If that contract can be upgraded, the listing also covers its future code.
- The list lives in one instance entry, so it is meant for tens of strategies, not thousands.
- The owner changes in two steps: `propose_owner`, then `accept_owner` signed by the new one. A second proposal replaces the first.

## Contracts with other modules

- **Vault** calls `is_listed(strategy) -> bool` at the address in `STRATEGIES_REGISTRY` (`vault/src/constants.rs`). Deploying a new registry means a new vault wasm.
- The address is derived from the deployer, the salt and the network, so it is known before the deployment. Only `GAYID3HFPR7XC7CIOYOEVEHZ6A2MDEYIUEA4BAWAB2OBSSYHQHRIPPER` can deploy there, with salt `c49d8ac07318ecb48922187bb0e5667983633d5b583d84e10c862f2ffce220ea` (SHA-256 of `defindex-strategies-registry`). Check it with `stellar contract id wasm --salt <salt> --source-account <deployer> --network <network>`.
