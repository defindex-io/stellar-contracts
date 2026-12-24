# Module docs

One doc per module, read only the one you are about to change. Rules: the "Module docs" section of `CLAUDE.md`.

| Doc | Source | One line |
|---|---|---|
| [vault.md](vault.md) | `vault/` | Share token, deposits, withdrawals, rebalance, fee reports |
| [strategies-registry.md](strategies-registry.md) | `strategies_registry/` | The list of strategies that vaults can add |
| [factory.md](factory.md) | `factory/` | Deploys vaults from a pinned WASM hash and stamps the protocol fee |
| [blend-strategy.md](blend-strategy.md) | `strategies/blend/` | Production strategy: Blend V2 supply with BLND auto-compounding via Soroswap |
| [reference-strategies.md](reference-strategies.md) | `strategies/{hodl,unsafe_hodl,fixed_apr,soroswap,xycloans}/` | Test fixtures and prototypes, not for production |
| [strategy-core.md](strategy-core.md) | `strategies/core/` | Published `DeFindexStrategyTrait`, `StrategyError` and strategy events |
| [common.md](common.md) | `common/` | `Strategy` / `AssetStrategySet` types shared by vault and factory |
| [integration-test.md](integration-test.md) | `integration-test/` | Cross-contract suite over the built WASM |
| [deploy-tooling.md](deploy-tooling.md) | `src/`, `bash/`, `configs.json`, `public/` | Deploy scripts, address books, network config, on-chain smoke tests |
