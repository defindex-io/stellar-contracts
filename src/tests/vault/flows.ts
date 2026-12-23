/**
 * Tests of what users and managers do with a vault: deposit, invest, unwind, swap, withdraw, rescue
 * and pause, for one or two assets with one or two strategies each.
 */
import { config } from "../../utils/env_config.js";
import { deadlineInOneHour } from "../../utils/tx.js";
import {
  deposit,
  getManagedFunds,
  getShares,
  getTotalSupply,
  Instruction,
  pauseStrategy,
  quoteExactIn,
  quoteExactOut,
  rebalance,
  rescue,
  TotalManagedFunds,
  unpauseStrategy,
  withdraw,
} from "../../utils/vault.js";
import { blendAsset, Context, createTestVault, units, unknownStrategy } from "../context.js";
import { assert, assertClose, ExpectedChange } from "../harness.js";
import { depositSeveralAssets } from "../multi_asset_deposit.js";

// Error codes, from vault/src/error.rs. TOKEN_BALANCE is the Stellar asset contract's own.
const TOKEN_BALANCE = 10;
const INSUFFICIENT_BALANCE = 111;
const UNSUPPORTED_ASSET = 116;
const AMOUNT_OVER_TOTAL_SUPPLY = 124;
const UNWIND_MORE_THAN_AVAILABLE = 128;
const UNAUTHORIZED = 130;
const STRATEGY_NOT_FOUND = 140;
const STRATEGY_PAUSED = 144;
const INSUFFICIENT_OUTPUT_AMOUNT = 160;
const EXCESSIVE_INPUT_AMOUNT = 161;
const SWAP_EXACT_IN_ERROR = 201;

const { external } = config();

const invest = (strategy: string, amount: bigint): Instruction => ({ type: "Invest", strategy, amount });
const unwind = (strategy: string, amount: bigint): Instruction => ({ type: "Unwind", strategy, amount });

const isPaused = async (vault: string, strategy: string) =>
  (await getManagedFunds(vault))
    .flatMap((asset) => asset.strategy_allocations)
    .find((allocation) => allocation.strategy_address === strategy)!.paused;

/** What burning `shares` must take out of the vault: idle funds first, then the strategies. */
function withdrawal(before: TotalManagedFunds[], shares: bigint, supply: bigint): ExpectedChange {
  const amounts = before.map((asset) => (asset.total_amount * shares) / supply);
  const idle = before.map((asset, i) => (amounts[i] < asset.idle_amount ? amounts[i] : asset.idle_amount));
  return { idle: idle.map((amount) => -amount), invested: amounts.map((amount, i) => idle[i] - amount) };
}

/** Withdraws, checking the vault's funds and that exactly those shares were burned. */
async function withdrawShares({ suite, user }: Context, step: string, vault: string, choose: (before: TotalManagedFunds[], supply: bigint) => bigint) {
  await suite.moves(step, vault, async (before) => {
    const supply = await getTotalSupply(vault);
    const owned = await getShares(vault, user.publicKey());
    const shares = choose(before, supply);
    const expected = withdrawal(before, shares, supply);
    const least = before.map((_, i) => ((-expected.idle![i] - expected.invested![i]) * 99n) / 100n);
    const result = await withdraw(vault, shares, least, user);
    assertClose(await getShares(vault, user.publicKey()), owned - shares, "the user's shares", 0n);
    return { result, expected };
  });
}

/** One asset, one strategy: every operation, and who may call it. */
export async function oneAssetOneStrategy(context: Context) {
  const { suite, addressBook, admin, user, stranger } = context;
  const asset = blendAsset(addressBook, "xlm", 1);
  const strategy = asset.strategies[0].address;
  const vault = await createTestVault(context, [asset]);

  await suite.moves("deposit", vault, async () => ({
    result: await deposit(vault, [units(10)], user),
    expected: { idle: [units(10)] },
  }));

  await suite.rejects("investing more than the idle funds", { code: [TOKEN_BALANCE] }, () =>
    rebalance(vault, [invest(strategy, units(20))], admin)
  );
  await suite.moves("invest", vault, async () => ({
    result: await rebalance(vault, [invest(strategy, units(5))], admin),
    expected: { idle: [-units(5)], invested: [units(5)] },
  }));
  await suite.moves("deposit and invest", vault, async () => ({
    result: await deposit(vault, [units(10)], user, { invest: true }),
    expected: { invested: [units(10)] },
  }));

  await suite.rejects("unwinding more than invested", { code: [UNWIND_MORE_THAN_AVAILABLE] }, () =>
    rebalance(vault, [unwind(strategy, units(100))], admin)
  );
  await suite.rejects("a rebalance by someone without a role", { code: [UNAUTHORIZED] }, () =>
    rebalance(vault, [unwind(strategy, units(5))], stranger)
  );
  await suite.moves("unwind", vault, async () => ({
    result: await rebalance(vault, [unwind(strategy, units(5))], admin),
    expected: { idle: [units(5)], invested: [-units(5)] },
  }));
  await suite.moves("invest and unwind in one rebalance", vault, async () => ({
    result: await rebalance(vault, [invest(strategy, units(7)), unwind(strategy, units(3))], admin),
    expected: { idle: [-units(4)], invested: [units(4)] },
  }));

  await suite.rejects("a withdrawal without shares", { code: [INSUFFICIENT_BALANCE] }, () =>
    withdraw(vault, units(0.1), [0n], stranger)
  );
  await suite.rejects("withdrawing more than the total supply", { code: [AMOUNT_OVER_TOTAL_SUPPLY] }, () =>
    withdraw(vault, units(100), [0n], user)
  );
  await suite.rejects("a withdrawal below its minimum", { code: [INSUFFICIENT_OUTPUT_AMOUNT] }, () =>
    withdraw(vault, units(1), [units(2)], user)
  );
  await withdrawShares(context, "withdraw from idle funds", vault, () => units(2));

  await suite.rejects("a rescue by someone without a role", { code: [UNAUTHORIZED] }, () =>
    rescue(vault, strategy, stranger)
  );
  await suite.rejects("a rescue of an unknown strategy", { code: [STRATEGY_NOT_FOUND] }, () =>
    rescue(vault, unknownStrategy(), admin)
  );
  await suite.moves("rescue", vault, async ([{ invested_amount }]) => {
    const result = await rescue(vault, strategy, admin);
    assert(await isPaused(vault, strategy), "the rescued strategy is not paused");
    return { result, expected: { idle: [invested_amount], invested: [-invested_amount] } };
  });
  await suite.rejects("investing in a paused strategy", { code: [STRATEGY_PAUSED] }, () =>
    rebalance(vault, [invest(strategy, units(1))], admin)
  );

  await suite.rejects("an unpause by someone without a role", { code: [UNAUTHORIZED] }, () =>
    unpauseStrategy(vault, strategy, stranger)
  );
  await suite.rejects("an unpause of an unknown strategy", { code: [STRATEGY_NOT_FOUND] }, () =>
    unpauseStrategy(vault, unknownStrategy(), admin)
  );
  await suite.step("unpause", async () => {
    const result = await unpauseStrategy(vault, strategy, admin);
    assert(!(await isPaused(vault, strategy)), "the strategy is still paused");
    return result;
  });
  await suite.rejects("a pause by someone without a role", { code: [UNAUTHORIZED] }, () =>
    pauseStrategy(vault, strategy, stranger)
  );
  await suite.step("pause", async () => {
    const result = await pauseStrategy(vault, strategy, admin);
    assert(await isPaused(vault, strategy), "the strategy is not paused");
    return result;
  });
}

/** One asset split between two strategies: how deposits and withdrawals are shared out. */
export async function oneAssetTwoStrategies(context: Context) {
  const { suite, addressBook, admin, user } = context;
  const asset = blendAsset(addressBook, "xlm", 2);
  const [first, second] = asset.strategies.map(({ address }) => address);
  const vault = await createTestVault(context, [asset]);

  await suite.moves("deposit", vault, async () => ({
    result: await deposit(vault, [units(10)], user),
    expected: { idle: [units(10)] },
  }));
  await suite.rejects("a rebalance whose second step cannot be paid", { code: [TOKEN_BALANCE] }, () =>
    rebalance(vault, [invest(first, units(5)), invest(second, units(20))], admin)
  );
  await suite.moves("invest in both", vault, async () => ({
    result: await rebalance(vault, [invest(first, units(5)), invest(second, units(5))], admin),
    expected: { idle: [-units(10)], strategies: [[units(5), units(5)]] },
  }));
  await suite.moves("deposit and invest, split in proportion", vault, async () => ({
    result: await deposit(vault, [units(10)], user, { invest: true }),
    expected: { strategies: [[units(5), units(5)]] },
  }));
  await suite.rejects("unwinding more than invested", { code: [UNWIND_MORE_THAN_AVAILABLE] }, () =>
    rebalance(vault, [unwind(first, units(5)), unwind(second, units(100))], admin)
  );
  await suite.moves("unwind from both", vault, async () => ({
    result: await rebalance(vault, [unwind(first, units(5)), unwind(second, units(5))], admin),
    expected: { idle: [units(10)], strategies: [[-units(5), -units(5)]] },
  }));
  await suite.moves("move everything from one to the other", vault, async ([{ strategy_allocations }]) => {
    const { amount } = strategy_allocations[0];
    const result = await rebalance(vault, [unwind(first, amount), invest(second, amount)], admin);
    return { result, expected: { strategies: [[-amount, amount]] } };
  });
  await withdrawShares(
    context,
    "withdraw more than the idle funds",
    vault,
    ([{ idle_amount, total_amount }], supply) => ((idle_amount + units(2)) * supply) / total_amount
  );
}

/** Two assets: proportional deposits, and swaps between them through Soroswap. */
export async function twoAssetsOneStrategy(context: Context) {
  const { suite, addressBook, admin, user } = context;
  const assets = [blendAsset(addressBook, "xlm", 1), blendAsset(addressBook, "usdc", 1)];
  const [xlm, usdc] = assets.map(({ address }) => address);
  const [xlmStrategy, usdcStrategy] = assets.map(({ strategies }) => strategies[0].address);
  const vault = await createTestVault(context, assets);
  const swap = { type: "SwapExactIn", token_in: xlm, token_out: usdc, amount_out_min: 0n } as const;

  await suite.moves("deposit", vault, async () => ({
    result: await deposit(vault, [units(10), units(20)], user),
    expected: { idle: [units(10), units(20)] },
  }));
  await suite.moves("invest", vault, async () => ({
    result: await rebalance(vault, [invest(xlmStrategy, units(5)), invest(usdcStrategy, units(10))], admin),
    expected: { idle: [-units(5), -units(10)], invested: [units(5), units(10)] },
  }));
  await suite.moves("deposit and invest, in the vault's proportion", vault, async () => ({
    // Offers more USDC than the 1:2 ratio needs: the vault must leave the excess with the user.
    result: await depositSeveralAssets(vault, [units(2.5), units(8)], user, { invest: true }),
    expected: { invested: [units(2.5), units(5)] },
  }));
  await suite.moves("unwind", vault, async () => ({
    result: await rebalance(vault, [unwind(xlmStrategy, units(5)), unwind(usdcStrategy, units(1))], admin),
    expected: { idle: [units(5), units(1)], invested: [-units(5), -units(1)] },
  }));

  await suite.rejects("a swap to an asset the vault does not have", { code: [UNSUPPORTED_ASSET] }, () => {
    const instruction = { ...swap, token_out: external.blnd_token, amount_in: units(1), deadline: deadlineInOneHour() };
    return rebalance(vault, [instruction], admin);
  });
  await suite.rejects("a swap past its deadline", { code: [SWAP_EXACT_IN_ERROR] }, () =>
    rebalance(vault, [{ ...swap, amount_in: units(1), deadline: 1n }], admin)
  );
  await suite.rejects("a swap that pays less than its minimum", { code: [SWAP_EXACT_IN_ERROR] }, async () => {
    const amount_out_min = (await quoteExactIn(units(1), xlm, usdc)) * 2n;
    return rebalance(vault, [{ ...swap, amount_in: units(1), amount_out_min, deadline: deadlineInOneHour() }], admin);
  });
  await suite.moves("swap an exact input", vault, async () => {
    const quote = await quoteExactIn(units(5), xlm, usdc);
    const amount_out_min = (quote * 98n) / 100n;
    const instruction = { ...swap, amount_in: units(5), amount_out_min, deadline: deadlineInOneHour() };
    const result = await rebalance(vault, [instruction], admin);
    return { result, expected: { idle: [-units(5), quote], tolerance: quote / 50n } };
  });

  const exactOut = { type: "SwapExactOut", token_in: usdc, token_out: xlm, amount_out: units(0.5) } as const;
  await suite.rejects("a swap that costs more than its maximum", { code: [EXCESSIVE_INPUT_AMOUNT] }, () =>
    rebalance(vault, [{ ...exactOut, amount_in_max: 1n, deadline: deadlineInOneHour() }], admin)
  );
  await suite.moves("swap for an exact output", vault, async () => {
    const quote = await quoteExactOut(units(0.5), usdc, xlm);
    const amount_in_max = (quote * 102n) / 100n;
    const result = await rebalance(vault, [{ ...exactOut, amount_in_max, deadline: deadlineInOneHour() }], admin);
    return { result, expected: { idle: [units(0.5), -quote], tolerance: quote / 50n } };
  });

  await withdrawShares(context, "withdraw from idle funds", vault, () => units(1));
  for (const [i, strategy] of [xlmStrategy, usdcStrategy].entries()) {
    await suite.moves(`rescue strategy ${i}`, vault, async (before) => {
      const amounts = before.map((asset, j) => (i === j ? asset.invested_amount : 0n));
      const result = await rescue(vault, strategy, admin);
      assert(await isPaused(vault, strategy), "the rescued strategy is not paused");
      return { result, expected: { idle: amounts, invested: amounts.map((amount) => -amount) } };
    });
  }
}

/** Two assets with two strategies each, the largest vault these tests build. */
export async function twoAssetsTwoStrategies(context: Context) {
  const { suite, addressBook, admin, user } = context;
  const assets = [blendAsset(addressBook, "xlm", 2), blendAsset(addressBook, "usdc", 2)];
  const [xlm, usdc] = assets.map(({ address }) => address);
  const [xlmStrategies, usdcStrategies] = assets.map(({ strategies }) => strategies.map(({ address }) => address));
  const vault = await createTestVault(context, assets);

  await suite.moves("deposit", vault, async () => ({
    result: await deposit(vault, [units(10), units(20)], user),
    expected: { idle: [units(10), units(20)] },
  }));
  await suite.moves("invest in the four strategies", vault, async () => ({
    result: await rebalance(
      vault,
      [...xlmStrategies.map((address) => invest(address, units(5))), ...usdcStrategies.map((address) => invest(address, units(10)))],
      admin
    ),
    expected: {
      idle: [-units(10), -units(20)],
      strategies: [
        [units(5), units(5)],
        [units(10), units(10)],
      ],
    },
  }));
  await suite.moves("deposit and invest in the four strategies", vault, async () => ({
    result: await depositSeveralAssets(vault, [units(1), units(2)], user, { invest: true }),
    expected: {
      strategies: [
        [units(0.5), units(0.5)],
        [units(1), units(1)],
      ],
    },
  }));
  await suite.moves("unwind, swap and invest in one rebalance", vault, async () => {
    const quote = await quoteExactIn(units(1), usdc, xlm);
    const least = (quote * 98n) / 100n;
    const result = await rebalance(
      vault,
      [
        unwind(usdcStrategies[0], units(1)),
        {
          type: "SwapExactIn",
          token_in: usdc,
          token_out: xlm,
          amount_in: units(1),
          amount_out_min: least,
          deadline: deadlineInOneHour(),
        },
        invest(xlmStrategies[1], least),
      ],
      admin
    );
    const strategies = [
      [0n, least],
      [-units(1), 0n],
    ];
    return { result, expected: { idle: [quote - least, 0n], strategies, tolerance: quote / 50n } };
  });
  await withdrawShares(context, "withdraw from the four strategies", vault, () => units(3));
}
