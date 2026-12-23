import { Address, Keypair, nativeToScVal, xdr } from "@stellar/stellar-sdk";
import { AddressBook } from "./address_book.js";
import { DRY_RUN } from "./cli.js";
import { callContract, deployContract, getTokenBalance, installContract, readContract } from "./contract.js";
import { config } from "./env_config.js";

const loadedConfig = config();

export const STRATEGIES = ["blend", "hodl", "fixed_apr"] as const;
export type Strategy = (typeof STRATEGIES)[number];

export function parseStrategy(value: string): Strategy {
  const strategy = STRATEGIES.find((name) => name === value);
  if (!strategy) throw new Error(`Unknown strategy '${value}'. Use one of: ${STRATEGIES.join(", ")}`);
  return strategy;
}

export function parseQuantity(value: string): number {
  const quantity = Number(value);
  if (!Number.isInteger(quantity) || quantity < 1) throw new Error(`'${value}' is not a valid number of strategies`);
  return quantity;
}

/** Contract address of an asset symbol, in any casing. */
export function resolveAsset(symbol: string | undefined): string {
  const { xlm, external } = loadedConfig;
  const assets: Record<string, string | undefined> = { xlm, usdc: external.usdc, cetes: external.cetes };
  const address = assets[symbol?.toLowerCase() ?? ""];
  if (!address) {
    const known = Object.keys(assets).filter((name) => assets[name]);
    throw new Error(`Unknown asset '${symbol ?? ""}' on ${loadedConfig.network}. Use one of: ${known.join(", ")}`);
  }
  return address;
}

/**
 * Who may harvest. Outside mainnet it is the key in .env when there is one, so that whoever
 * deploys a test strategy can also harvest it.
 */
export function defaultKeeper(): string {
  if (loadedConfig.network !== "mainnet" && loadedConfig.hasUser("BLEND_KEEPER_SECRET_KEY")) {
    return loadedConfig.getUser("BLEND_KEEPER_SECRET_KEY").publicKey();
  }
  return loadedConfig.settings.blend_keeper;
}

/** `init_args` of `BlendStrategy::__constructor`, in order. */
export const blendInitArgs = (pool: string, rewardThreshold: bigint, keeper: string): xdr.ScVal =>
  xdr.ScVal.scvVec([
    new Address(pool).toScVal(),
    new Address(loadedConfig.external.blnd_token).toScVal(),
    new Address(loadedConfig.external.soroswap_router).toScVal(),
    nativeToScVal(rewardThreshold, { type: "i128" }),
    new Address(keeper).toScVal(),
  ]);

/** Blend pool the test strategies of an asset use. */
function poolOf(asset: string): string {
  const { blend_pool, blend_pool_cetes, cetes } = loadedConfig.external;
  return asset === cetes && blend_pool_cetes ? blend_pool_cetes : blend_pool;
}

function initArgs(strategy: Strategy, asset: string): xdr.ScVal {
  switch (strategy) {
    case "blend": {
      return blendInitArgs(poolOf(asset), 40n, defaultKeeper());
    }
    case "hodl":
      return xdr.ScVal.scvVec([]);
    case "fixed_apr":
      return xdr.ScVal.scvVec([nativeToScVal(1000, { type: "u32" })]); // 10%
  }
}

/**
 * Amount of the first deposit of a Blend strategy, which sets aside 1000 bTokens. Deploy scripts
 * make it right after deploying. The extra 1% covers interest accrued before it is included.
 */
export async function firstDepositAmount(pool: string, asset: string): Promise<bigint> {
  const reserve = await readContract<{ data: { b_rate: bigint } }>(pool, "get_reserve", [new Address(asset).toScVal()]);
  return (reserve.data.b_rate * 1011n) / 1_000_000_000_000n + 1n;
}

export async function makeFirstDeposit(strategy: string, pool: string, asset: string, from: Keypair) {
  const amount = await firstDepositAmount(pool, asset);
  const args = [nativeToScVal(amount, { type: "i128" }), new Address(from.publicKey()).toScVal()];
  const { hash } = await callContract(strategy, "deposit", args, from);
  console.log(`  first deposit of ${amount} stroops: ${hash}`);
}

/** Key of a test strategy in `.soroban/`, for example `xlm_blend_strategy_0`. */
export const strategyKey = (asset: string, index = 0, strategy: Strategy = "blend") =>
  `${asset.toLowerCase()}_${strategy}_strategy_${index}`;

/**
 * Deploys `quantity` copies of a strategy under `strategyKey(asset, 0..quantity-1)`. The first
 * deposit of the Blend ones comes from TEST_USER, who needs a little of the asset.
 */
export async function deployTestStrategies(asset: string, strategy: Strategy, quantity: number, admin: Keypair) {
  const { network } = loadedConfig;
  if (network === "mainnet") {
    throw new Error("These are test strategies. On mainnet use deploy-blend, which also makes the first deposit.");
  }
  if (strategy === "blend" && network !== "testnet") throw new Error(`Blend is not deployed on ${network}`);
  const assetAddress = resolveAsset(asset);
  const addressBook = AddressBook.loadFromFile(network);
  const wasmKey = `${strategy}_strategy`;
  if (strategy === "blend" && !DRY_RUN) {
    const depositor = loadedConfig.getUser("TEST_USER").publicKey();
    const needed = (await firstDepositAmount(poolOf(assetAddress), assetAddress)) * BigInt(quantity);
    if ((await getTokenBalance(assetAddress, depositor)) < needed) {
      throw new Error(`TEST_USER (${depositor}) needs ${needed} stroops of ${asset}. On testnet, setup-testnet provides them.`);
    }
  }
  await installContract(wasmKey, addressBook, admin);
  for (let i = 0; i < quantity; i++) {
    const args = [new Address(assetAddress).toScVal(), initArgs(strategy, assetAddress)];
    const contractId = await deployContract(strategyKey(asset, i, strategy), wasmKey, addressBook, args, admin);
    if (strategy === "blend" && !DRY_RUN) {
      await makeFirstDeposit(contractId, poolOf(assetAddress), assetAddress, loadedConfig.getUser("TEST_USER"));
    }
  }
}
