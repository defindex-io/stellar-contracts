import { Address, Keypair, nativeToScVal, scValToNative, xdr } from "@stellar/stellar-sdk";
import { callContract, readContract } from "./contract.js";
import { config } from "./env_config.js";

/** One asset of a vault and the strategies it can be invested in. */
export interface VaultAsset {
  address: string;
  strategies: { name: string; address: string; paused: boolean }[];
}

export interface TotalManagedFunds {
  asset: string;
  idle_amount: bigint;
  invested_amount: bigint;
  total_amount: bigint;
  strategy_allocations: { strategy_address: string; amount: bigint; paused: boolean }[];
}

export interface VaultSettings {
  emergencyManager: string;
  feeReceiver: string;
  manager: string;
  rebalanceManager: string;
  /** Vault fee on gains, in basis points. */
  feeBps: number;
  name: string;
  symbol: string;
  upgradable: boolean;
}

export type Instruction =
  | { type: "Invest" | "Unwind"; strategy: string; amount: bigint }
  | {
      type: "SwapExactIn";
      token_in: string;
      token_out: string;
      amount_in: bigint;
      amount_out_min: bigint;
      /** Unix seconds. */
      deadline: bigint;
    }
  | {
      type: "SwapExactOut";
      token_in: string;
      token_out: string;
      amount_out: bigint;
      amount_in_max: bigint;
      /** Unix seconds. */
      deadline: bigint;
    };

const address = (value: string) => new Address(value).toScVal();
const i128 = (value: bigint) => nativeToScVal(value, { type: "i128" });
const u64 = (value: bigint) => nativeToScVal(value, { type: "u64" });
const string = (value: string) => nativeToScVal(value, { type: "string" });
const vec = (values: xdr.ScVal[]) => xdr.ScVal.scvVec(values);
const map = (entries: [xdr.ScVal, xdr.ScVal][]) =>
  xdr.ScVal.scvMap(entries.map(([key, val]) => new xdr.ScMapEntry({ key, val })));
const struct = (fields: Record<string, xdr.ScVal>) =>
  map(Object.entries(fields).map(([name, value]) => [xdr.ScVal.scvSymbol(name), value]));

export const encodeInstructions = (instructions: Instruction[]): xdr.ScVal =>
  vec(
    instructions.map((step) => {
      const tag = xdr.ScVal.scvSymbol(step.type);
      switch (step.type) {
        case "Invest":
        case "Unwind":
          return vec([tag, address(step.strategy), i128(step.amount)]);
        case "SwapExactIn":
          return vec([
            tag,
            address(step.token_in),
            address(step.token_out),
            i128(step.amount_in),
            i128(step.amount_out_min),
            u64(step.deadline),
          ]);
        case "SwapExactOut":
          return vec([
            tag,
            address(step.token_in),
            address(step.token_out),
            i128(step.amount_out),
            i128(step.amount_in_max),
            u64(step.deadline),
          ]);
      }
    })
  );

/** Arguments of `DeFindexFactory::create_defindex_vault`, in order. */
export const encodeCreateVault = (assets: VaultAsset[], settings: VaultSettings): xdr.ScVal[] => [
  // Keys are the `RolesDataKey` discriminants in vault/src/access.rs.
  map(
    [settings.emergencyManager, settings.feeReceiver, settings.manager, settings.rebalanceManager].map((role, key) => [
      xdr.ScVal.scvU32(key),
      address(role),
    ])
  ),
  nativeToScVal(settings.feeBps, { type: "u32" }),
  vec(
    assets.map((asset) =>
      struct({
        address: address(asset.address),
        strategies: vec(
          asset.strategies.map((strategy) =>
            struct({
              address: address(strategy.address),
              name: string(strategy.name),
              paused: xdr.ScVal.scvBool(strategy.paused),
            })
          )
        ),
      })
    )
  ),
  address(config().external.soroswap_router),
  map([
    [string("name"), string(settings.name)],
    [string("symbol"), string(settings.symbol)],
  ]),
  xdr.ScVal.scvBool(settings.upgradable),
];

/** Creates a vault through the factory. The address is only final when the result is `SUCCESS`. */
export async function createVault(factory: string, assets: VaultAsset[], settings: VaultSettings, source: Keypair) {
  const result = await callContract(factory, "create_defindex_vault", encodeCreateVault(assets, settings), source);
  return { ...result, address: scValToNative(result.returnValue) as string };
}

export interface DepositOptions {
  /** Invest right away, in the proportions the vault already has. */
  invest?: boolean;
  /** Least the vault may take of each asset. Defaults to zero. */
  min?: bigint[];
}

export const encodeDeposit = (
  amounts: bigint[],
  user: string,
  { invest = false, min = amounts.map(() => 0n) }: DepositOptions = {}
): xdr.ScVal[] => [vec(amounts.map(i128)), vec(min.map(i128)), address(user), xdr.ScVal.scvBool(invest)];

/** Deposits into a vault. */
export const deposit = (vault: string, amounts: bigint[], user: Keypair, options?: DepositOptions) =>
  callContract(vault, "deposit", encodeDeposit(amounts, user.publicKey(), options), user);

export const withdraw = (vault: string, shares: bigint, min: bigint[], user: Keypair) =>
  callContract(vault, "withdraw", [i128(shares), vec(min.map(i128)), address(user.publicKey())], user);

export const rebalance = (vault: string, instructions: Instruction[], caller: Keypair) =>
  callContract(vault, "rebalance", [address(caller.publicKey()), encodeInstructions(instructions)], caller);

const onStrategy = (method: string) => (vault: string, strategy: string, caller: Keypair) =>
  callContract(vault, method, [address(strategy), address(caller.publicKey())], caller);

/** Withdraws everything from a strategy and pauses it. */
export const rescue = onStrategy("rescue");
export const pauseStrategy = onStrategy("pause_strategy");
export const unpauseStrategy = onStrategy("unpause_strategy");

export const setManager = (vault: string, next: string, manager: Keypair) =>
  callContract(vault, "set_manager", [address(next)], manager);
export const setEmergencyManager = (vault: string, next: string, manager: Keypair) =>
  callContract(vault, "set_emergency_manager", [address(next)], manager);
export const setRebalanceManager = (vault: string, next: string, manager: Keypair) =>
  callContract(vault, "set_rebalance_manager", [address(next)], manager);
export const setFeeReceiver = (vault: string, next: string, caller: Keypair) =>
  callContract(vault, "set_fee_receiver", [address(caller.publicKey()), address(next)], caller);

export const upgradeVault = (vault: string, wasmHash: string, manager: Keypair) =>
  callContract(vault, "upgrade", [xdr.ScVal.scvBytes(Buffer.from(wasmHash, "hex"))], manager);

export const getManagedFunds = (vault: string) =>
  readContract<TotalManagedFunds[]>(vault, "fetch_total_managed_funds");
export const getTotalSupply = (vault: string) => readContract<bigint>(vault, "total_supply");
export const getShares = (vault: string, owner: string) => readContract<bigint>(vault, "balance", [address(owner)]);

/** What the Soroswap router would pay for `amount` of `tokenIn` right now. */
export async function quoteExactIn(amount: bigint, tokenIn: string, tokenOut: string): Promise<bigint> {
  const path = vec([address(tokenIn), address(tokenOut)]);
  const amounts = await readContract<bigint[]>(config().external.soroswap_router, "router_get_amounts_out", [
    i128(amount),
    path,
  ]);
  return amounts[amounts.length - 1];
}

/** What the Soroswap router would charge in `tokenIn` for exactly `amount` of `tokenOut`. */
export async function quoteExactOut(amount: bigint, tokenIn: string, tokenOut: string): Promise<bigint> {
  const path = vec([address(tokenIn), address(tokenOut)]);
  const amounts = await readContract<bigint[]>(config().external.soroswap_router, "router_get_amounts_in", [
    i128(amount),
    path,
  ]);
  return amounts[0];
}
