# Deploy Tooling

**Source:** `src/`, `bash/`, `configs.json`, `public/`, `package.json`

## Purpose

TypeScript and bash scripts that install WASM, deploy the factory, strategies and vaults, maintain address books, and run on-chain smoke tests. This is the only module that touches secrets and live networks, and `public/<network>.contracts.json` is the checked-in record of what is deployed, which other consumers read.

## Gotchas & invariants

### Paths and broken scripts

- **Compiled-relative paths.** Every `package.json` script except `build` runs `tsc` and executes from `dist/`. `AddressBook.loadFromFile(network, path)` resolves `path` against the compiled file's `__dirname`, not the source tree, and swallows read errors into an empty book; a wrong path surfaces later as "unable to find address for X".
- `AddressBook.writeToFile()` always creates `../../.soroban/` and writes back to the path it loaded from, even a `public/` book.
- **`src/publish_addresses.ts` does not work in this repo**: it hardcodes `/workspace/apps/contracts/.soroban` and `/workspace/public` from the old monorepo docker workspace. Copy address books by hand.
- **`bash/deploy-blend-strategy.sh` resolves the contracts file too high** (`$SCRIPT_DIR/../../../public/...`; here it is `$SCRIPT_DIR/../public/...`). The deploy works; the optional "store this address" step fails.
- **`yarn build` calls `docker-compose`** with no compose file in this repo; use `make build`. The root `README.md` still describes `apps/contracts/` and a docker workspace.
- **`src/deploy_adapter.ts` cannot work**: `CONTRACT_REL_PATH` maps `soroswap_adapter` to `soroswap_adapter.optimized.wasm`, but the crate builds `soroswap_strategy.optimized.wasm`. It has no `package.json` script. `CONTRACT_REL_PATH` has no entry for `unsafe_hodl_strategy` or the xycloans adapter.
- **`yarn test <network> -bs` / `-bv`** are listed in the help text but their cases are commented out, so they fall through and exit silently.

### Configuration

- `EnvConfig.loadFromFile` rejects any required field that is missing or empty, so the `standalone` and `futurenet` entries in `configs.json` (blank role fields) fail as committed.
- Mainnet's RPC URL comes from `MAINNET_RPC_URL` in `.env`; other networks read `soroban_rpc_url` from `configs.json`. Mainnet intentionally has no `soroban_rpc_url` there.
- The admin keypair is `DEPLOYER_SECRET_KEY`, non-null-asserted: a missing key throws inside `Keypair.fromSecret`. Never commit real values; `.env.example` lists the variables.
- **`reward_threshold` in `blend_deploy_config.json` is ignored** by the TypeScript paths: `constructBlendStrategyArgs` (`deploy_blend.ts`) and `deploy_tools.ts` both hardcode `40`. Only `bash/deploy-blend-strategy.sh` takes a value.

### Blend deploys

- `deployBlendStrategy` refuses to run below 35 XLM of admin balance, checks the admin holds enough of each asset, and makes a bootstrap deposit right after each deploy. The amount, `b_rate * 1001 / 1e12 + 1`, is the minimum that clears the strategy's 1000-share first-deposit floor; skipping it leaves the strategy unusable for a small first depositor.
- `bash/deploy-blend-strategy.sh` deploys from an already-uploaded WASM hash pinned in the script and builds the typed `init_args` JSON by hand; keep its arg order in sync with `BlendStrategy::__constructor`.

### Address books

- Three layers: `.soroban/<network>.contracts.json` (written by scripts, gitignored), `public/<network>.contracts.json` (checked in), and a second `public/` lookup further up used by `src/deploy_vault.ts`.
- Strategy keys differ by network: testnet uses `USDC_blend_strategy`, mainnet `usdc_blend_autocompound_<pool>_strategy`. `deploy_vault.ts` builds `${asset}_${strategy}_strategy` from the raw CLI argument, so casing matters.
- `public/deprecated.contracts.json` holds retired addresses. Do not treat it as live.

### SDK 17 XDR

- XDR values are read-only class instances: fields and union arms are properties, not methods (`resources.instructions`, not `resources.instructions()`), enums are singletons (`xdr.ContractDataDurability.persistent`), and bytes are `Uint8Array`, so hex goes through `xdr.encodeBytes(bytes, "hex")`.
- `invoke()` returns `Promise<any>`, so `tsc` does not check callers: a leftover `.foo()` accessor compiles and throws at runtime.
- `invokeTransaction` raises the simulated resource fee through a fresh `SorobanDataBuilder` because the data cannot be mutated in place.
- `bumpContractInstance` / `bumpContractCode` have no callers in `src/` and are untested against a network.

### Repo hygiene

- `node_modules/` is not in `.gitignore`. Check before `git add -A`.

## Contracts with other modules

- **Factory**: `deploy_vault.ts` calls `create_defindex_vault`; its argument order must match [`factory.md`](factory.md).
- **Blend strategy**: `init_args` built in `deploy_blend.ts`, `deploy_tools.ts` and the bash script must match the constructor order in [`blend-strategy.md`](blend-strategy.md).
- **WASM filenames**: `CONTRACT_REL_PATH` depends on Cargo package names; renaming a crate breaks install.

## Testing

- `npx tsc` is the only offline check. Requires Node `>=22.12.0` (the `@stellar/stellar-sdk` 17.x floor).
- `src/tests/` (`yarn test <network> <flag>`) runs against a live network: it needs a funded `DEPLOYER_SECRET_KEY`, a `TEST_USER`, a deployed factory and strategies, and on testnet a USDC trustline. For offline coverage use the Rust suites ([`integration-test.md`](integration-test.md)).
