# Deploy Tooling

**Source:** `src/`, `bash/`, `configs.json`, `public/`, `package.json`

## Purpose

TypeScript and bash scripts that install WASM, deploy the factory, strategies and vaults, maintain address books, and run on-chain tests. This is the only module that touches secrets and live networks, and `public/<network>.contracts.json` is the checked-in record of what is deployed, which other consumers read. What each script and each test does is in [`src/README.md`](../../src/README.md) and in the header of every file.

## Gotchas & invariants

### Sending transactions

- **Mainnet simulates unless `--send` is passed**; the other networks send unless `--dry-run` is. `DRY_RUN` (`utils/cli.ts`) is the only switch, and `invoke` in `utils/tx.ts` is the only place that signs contract calls. Keep both true.
- `invoke` throws unless the transaction ends in `SUCCESS`. Do not catch its errors to print them: `runScript` turns them into exit code 1.
- **A dry run cannot simulate what depends on an earlier step.** Uploading new WASM and deploying it are two transactions, so the second is only described.
- The scripts run straight from `src/` with `tsx`. There is no `dist/`, and paths hang from `REPO_ROOT`, not from the working directory.
- Several RPC nodes sit behind one URL. `tx.ts` remembers the ledger of its last transaction and repeats a simulation that comes from an older one.

### Configuration

- Mainnet's RPC URL comes from `MAINNET_RPC_URL` in `.env`; it intentionally has none in `configs.json`.
- `external` in `configs.json` holds contracts that are not ours. They do not go in `public/`, which only lists ours.
- `configs.json` is what the next deploy will use, not what is deployed. Read the contract to know the current fee, keeper or roles.

### Mainnet WASM

- `deploy-factory` and `deploy-blend` use the hashes in `public/mainnet.contracts.json`. `--new-wasm` uploads the local build instead.

### Blend deploys

- A strategy keeps 1000 bTokens of its first deposit (`strategies/blend/src/reserves.rs`). `makeFirstDeposit` pays it right after each deploy.
- `bash/deploy-blend-strategy.sh` deploys from an already-uploaded WASM hash pinned in the script and builds the typed `init_args` JSON by hand; keep its arg order in sync with `BlendStrategy::__constructor`.
- `harvest-blend` requires a minimum output, encoded as a 16-byte big-endian `i128`.

### Vaults

- With several assets, the vault sets the amount of each one when the deposit executes. The tests use `depositSeveralAssets`, which authorizes a small range; an application should authorize a single amount.
- The factory numbers its vaults, so the tests create them one at a time.
- Swap deadlines are in seconds.

### Address books

- `.soroban/<network>.contracts.json` is written by the scripts and gitignored; `public/<network>.contracts.json` is checked in. An address is recorded only after its transaction is confirmed.
- Strategy keys differ: tests use `xlm_blend_strategy_0`, `public/testnet` uses `USDC_blend_strategy`, mainnet `usdc_blend_autocompound_<pool>_strategy`.
- `public/deprecated.contracts.json` holds retired addresses. Do not treat it as live.

### On-chain tests

- Contract errors that depend on a signature appear in simulation in two ways: a stranger calling with their own address gets a contract code, while a function that requires the manager's own signature reports a missing signer. `rejects` takes either; pick the one the contract gives.
- The upgrade test installs the factory's code in the vault, to check that the code changes.
- The Blend testnet faucet pays an account only the assets it has no trustline for, so once. `setup-testnet` uses a throwaway account each time.

## Contracts with other modules

- **Factory**: `encodeCreateVault` (`utils/vault.ts`) must match the argument order in [`factory.md`](factory.md).
- **Blend strategy**: `blendInitArgs` (`utils/deploy_tools.ts`) and the bash script must match the constructor order in [`blend-strategy.md`](blend-strategy.md).
- **WASM filenames**: `utils/contract.ts` depends on Cargo package names; renaming a crate breaks install.

## Testing

- `yarn typecheck` is the only offline check. Requires Node `>=22.18.0`.
- `yarn test testnet -a` after `yarn setup-testnet testnet`. For offline coverage use the Rust suites ([`integration-test.md`](integration-test.md)).
