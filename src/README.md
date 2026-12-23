# TypeScript tooling

Scripts that deploy the contracts, and tests that exercise them on testnet. Every file starts with
a comment that says what it does, how to run it, what it needs and what it writes.

## Run the tests

```bash
yarn install
make build                    # the WASM the scripts upload, see the root README for the Rust version
yarn setup-testnet testnet    # accounts, USDC, factory and strategies. Only once.
yarn test testnet -a
```

`setup-testnet` only does what is missing. Run it again after changing a contract, or when testnet
is reset, which happens every few months.

## Scripts

Run them as `yarn <script> <network>`. On mainnet every script only simulates unless you pass
`--send`; on the other networks they send unless you pass `--dry-run`. `--verbose` prints every
transaction. They exit with 1 if anything failed.

| Script | What it is for |
|---|---|
| `setup-testnet` | Prepares everything the tests need, from zero. |
| `test` | Runs the on-chain tests below. |
| `deploy-factory` | Uploads the vault and factory code and deploys a factory. |
| `deploy-blend` | Deploys the production Blend strategies of `strategies/blend_deploy_config.json`. |
| `deploy-strategies` | Deploys copies of a strategy for the tests. |
| `multi-deploy-blend` | Same as `deploy-strategies`, with the old argument order. |
| `deploy-vault` | Creates a vault through the factory, with the roles of `configs.json`. |
| `harvest-blend` | Claims and reinvests the BLND of a strategy. |
| `publish-addresses` | Copies new deployments from `.soroban/` into `public/`. |
| `vault-example` | Operates one vault by hand. |
| `deploy-adapter` | Deploys the Soroswap strategy, a prototype. |
| `count-lines` | Counts the lines of the production contracts. Offline. |
| `typecheck` | Checks the types of everything here. Offline. |

## What the tests check

The tests use real contracts: Blend V2 pools, the Soroswap router, and the vault, factory and
strategies built from this repository. Each one creates its own accounts and its own vault, so they
run at the same time.

A step that moves money passes only if the idle and invested funds of the vault changed by the
expected amount, give or take 1000 stroops of interest. A step called "rejects ..." passes only if
the call failed with the expected contract error, or for lack of the expected signature.

| Flag | Test | What it covers |
|---|---|---|
| `-oaos` | One asset, one strategy | Deposit with and without investing. Invest, unwind, and both in one rebalance. Withdraw from idle funds, burning exactly those shares. Rescue, pause and unpause. Rejects: investing or unwinding more than there is, investing in a paused strategy, unknown strategies, withdrawing without shares, above the supply or below the minimum, and every manager action from an account without a role. |
| `-oats` | One asset, two strategies | A deposit is invested in proportion to what each strategy holds. Moving everything from one strategy to the other. A withdrawal larger than the idle funds takes the rest from the strategies. Rejects: a rebalance whose second step cannot be paid, and unwinding more than a strategy holds. |
| `-taos` | Two assets, one strategy each | A deposit takes the assets in the vault's proportion and leaves the excess with the user. Swaps through Soroswap with exact input and exact output, within 2% of the quote. Rejects: a swap to a foreign asset, past its deadline, or outside its price limit. Rescue of each strategy. |
| `-tats` | Two assets, two strategies each | The largest vault: invest, deposit and withdraw across four strategies, and unwind, swap and invest in one rebalance. Watch its resource table when a contract grows. |
| `-gov` | Roles and upgrade | Each role can be handed over by the manager and by nobody else, and the previous manager loses control. Only the manager can upgrade, and the upgrade changes the code. |
| `-bs` | Blend strategy | Deposit, partial and full withdrawal calling the strategy directly. Harvest by the keeper. Rejects: a deposit of zero, withdrawing more than the balance, and a harvest by anyone else. |
| `-hodl` | Vault over the hodl strategy | It earns nothing, so deposit, invest and withdraw must match to the stroop. |

Fees and the sale of BLND in a harvest depend on time passing, so the Rust tests cover them.

## Shared code

| File | What it does |
|---|---|
| `tests/harness.ts` | `Suite`, with the assertions `step`, `moves` and `rejects`. |
| `tests/context.ts` | Fresh accounts and the vault of each test. |
| `tests/multi_asset_deposit.ts` | Deposits into an invested vault with several assets. Tests only, read its comment. |
| `utils/cli.ts` | Arguments, flags and exit codes. |
| `utils/env_config.ts` | `configs.json` and `.env`. |
| `utils/address_book.ts` | `.soroban/` and `public/`. |
| `utils/tx.ts` | Simulates, signs, sends and waits. Throws unless the transaction succeeded. |
| `utils/relayer.ts` | Sends through OpenZeppelin Channels when `CHANNELS_API_KEY` is set. |
| `utils/contract.ts` | Uploads, deploys, calls and reads contracts. |
| `utils/deploy_tools.ts` | Constructor arguments and the first deposit of the strategies. |
| `utils/vault.ts` | The vault's functions as typed TypeScript. |

To add a test, write a function that takes a `Context`, and add it to `TESTS` in `tests/mainTest.ts`
and to the table above.
