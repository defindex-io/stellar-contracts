/**
 * Deploys the production Blend strategies listed in blend_deploy_config.json, each followed by the
 * strategy's first deposit.
 *
 *   yarn deploy-blend <network> <asset|all> [pool name]
 *
 * Checks every balance before the first transaction.
 *
 * Needs:  DEPLOYER_SECRET_KEY with 35 XLM and a little of each asset. On mainnet it uses the WASM
 *         already published in `public/`, unless you pass --new-wasm.
 * Writes: <asset>_blend_<name>_<pool>_strategy in .soroban/<network>.contracts.json.
 * Mainnet only simulates unless you pass --send.
 */
import { Address } from "@stellar/stellar-sdk";
import { readFileSync } from "node:fs";
import { AddressBook } from "../utils/address_book.js";
import { DRY_RUN, positionals, runScript } from "../utils/cli.js";
import { deployContract, ensureFunded, getTokenBalance, installContract } from "../utils/contract.js";
import { blendInitArgs, firstDepositAmount, makeFirstDeposit } from "../utils/deploy_tools.js";
import { config } from "../utils/env_config.js";

interface BlendStrategy {
  name: string;
  keeper: string;
  asset: string;
  asset_symbol: string;
  reward_threshold: string;
  blend_pool_address: string;
  blend_pool_name: string;
}

const FIELDS = [
  "name",
  "keeper",
  "asset",
  "asset_symbol",
  "reward_threshold",
  "blend_pool_address",
  "blend_pool_name",
] as const satisfies readonly (keyof BlendStrategy)[];

const MIN_XLM_BALANCE = 35_0000000n;

function loadStrategies(network: string, symbol: string, pool?: string): BlendStrategy[] {
  const file = JSON.parse(readFileSync(new URL("./blend_deploy_config.json", import.meta.url), "utf8"));
  const all: BlendStrategy[] = file[network]?.strategies ?? [];
  all.forEach((strategy, i) => {
    const missing = FIELDS.filter((field) => !strategy[field]);
    if (missing.length > 0) throw new Error(`blend_deploy_config.json: ${network}[${i}] is missing ${missing.join(", ")}`);
  });
  const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();
  const chosen = all.filter(
    (strategy) =>
      (symbol === "all" || same(strategy.asset_symbol, symbol)) && (!pool || same(strategy.blend_pool_name, pool))
  );
  if (chosen.length === 0) throw new Error(`blend_deploy_config.json has no ${symbol} ${pool ?? ""} strategy on ${network}`);
  return chosen;
}

const strategyKey = ({ asset_symbol, name, blend_pool_name }: BlendStrategy) =>
  `${asset_symbol.toLowerCase()}_blend_${name}_${blend_pool_name}_strategy`;

await runScript(async () => {
  const { network, admin, xlm } = config();
  const [, symbol, pool] = positionals;
  if (!symbol) throw new Error("Pass an asset symbol from blend_deploy_config.json, or 'all'");
  const strategies = loadStrategies(network, symbol, pool);
  const addressBook = AddressBook.loadFromFile(network);
  const deployer = admin.publicKey();
  await ensureFunded(deployer);

  // Check every balance before the first transaction.
  const require = (ok: boolean, message: string) => {
    if (ok) return;
    if (!DRY_RUN) throw new Error(message);
    console.log(`WARNING: ${message}`);
  };
  const xlmBalance = await getTokenBalance(xlm, deployer);
  require(xlmBalance >= MIN_XLM_BALANCE, `${deployer} needs 35 XLM and has ${Number(xlmBalance) / 1e7}`);
  const needed = new Map<string, bigint>();
  for (const strategy of strategies) {
    needed.set(strategy.asset, (needed.get(strategy.asset) ?? 0n) + (await firstDepositAmount(strategy.blend_pool_address, strategy.asset)));
  }
  for (const [asset, amount] of needed) {
    const balance = await getTokenBalance(asset, deployer);
    require(balance >= amount, `${deployer} needs ${amount} stroops of ${asset} for the first deposits and has ${balance}`);
  }

  await installContract("blend_strategy", addressBook, admin);
  for (const strategy of strategies) {
    const key = strategyKey(strategy);
    console.log(`${key}: pool ${strategy.blend_pool_address}, keeper ${strategy.keeper}`);
    const args = [
      new Address(strategy.asset).toScVal(),
      blendInitArgs(strategy.blend_pool_address, BigInt(strategy.reward_threshold), strategy.keeper),
    ];
    const contractId = await deployContract(key, "blend_strategy", addressBook, args, admin);
    if (!DRY_RUN) await makeFirstDeposit(contractId, strategy.blend_pool_address, strategy.asset, admin);
  }
});
