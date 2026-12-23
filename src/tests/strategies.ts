/**
 * Tests of the strategies: Blend called directly, and a vault over the hodl strategy.
 */
import { Address, Keypair, nativeToScVal } from "@stellar/stellar-sdk";
import { encodeMinimumOutput } from "../strategies/harvest_blend.js";
import { callContract, readContract } from "../utils/contract.js";
import { strategyKey } from "../utils/deploy_tools.js";
import { config } from "../utils/env_config.js";
import { SentResult } from "../utils/tx.js";
import { deposit, rebalance, withdraw } from "../utils/vault.js";
import { Context, createTestVault, units } from "./context.js";
import { assertClose } from "./harness.js";

// Error codes, from strategies/core/src/error.rs.
const INSUFFICIENT_BALANCE = 412;
const ONLY_POSITIVE_AMOUNT_ALLOWED = 417;
const NOT_AUTHORIZED = 418;

const loadedConfig = config();
const address = (value: string) => new Address(value).toScVal();
const i128 = (value: bigint) => nativeToScVal(value, { type: "i128" });

/** The Blend strategy called directly, without a vault, and its harvest. */
export async function blendStrategy({ suite, addressBook, user, stranger }: Context) {
  const strategy = addressBook.getContractId(strategyKey("xlm"));
  const keeper = loadedConfig.getUser("BLEND_KEEPER_SECRET_KEY");
  const owner = user.publicKey();
  const balance = () => readContract<bigint>(strategy, "balance", [address(owner)]);
  const harvest = (from: Keypair, minimum: bigint) =>
    callContract(strategy, "harvest", [address(from.publicKey()), encodeMinimumOutput(minimum)], from);

  const changes = (step: string, amount: bigint, run: () => Promise<SentResult>) =>
    suite.step(step, async () => {
      const before = await balance();
      const result = await run();
      assertClose(await balance(), before + amount, "the balance in the strategy");
      return result;
    });

  await changes("deposit", units(10), () => callContract(strategy, "deposit", [i128(units(10)), address(owner)], user));
  await suite.rejects("a deposit of zero", { code: [ONLY_POSITIVE_AMOUNT_ALLOWED] }, () =>
    callContract(strategy, "deposit", [i128(0n), address(owner)], user)
  );
  await changes("withdraw a part", -units(4), () =>
    callContract(strategy, "withdraw", [i128(units(4)), address(owner), address(owner)], user)
  );
  await suite.rejects("withdrawing more than the balance", { code: [INSUFFICIENT_BALANCE] }, () =>
    callContract(strategy, "withdraw", [i128(units(100)), address(owner), address(owner)], user)
  );
  await suite.rejects("a harvest by someone who is not the keeper", { code: [NOT_AUTHORIZED] }, () =>
    harvest(stranger, 0n)
  );
  await suite.step("harvest", () => harvest(keeper, 0n));
  await suite.step("withdraw the rest", async () => {
    const result = await callContract(strategy, "withdraw", [i128(await balance()), address(owner), address(owner)], user);
    assertClose(await balance(), 0n, "the balance in the strategy");
    return result;
  });
}

/** A vault over the hodl strategy, which earns nothing: every amount must match to the stroop. */
export async function hodlVault(context: Context) {
  const { suite, addressBook, admin, user } = context;
  const strategy = addressBook.getContractId(strategyKey("xlm", 0, "hodl"));
  const strategies = [{ name: "Hodl", address: strategy, paused: false }];
  const vault = await createTestVault(context, [{ address: loadedConfig.xlm, strategies }]);

  await suite.moves("deposit", vault, async () => ({
    result: await deposit(vault, [units(10)], user),
    expected: { idle: [units(10)], tolerance: 0n },
  }));
  await suite.moves("invest", vault, async () => ({
    result: await rebalance(vault, [{ type: "Invest", strategy, amount: units(8) }], admin),
    expected: { idle: [-units(8)], invested: [units(8)], tolerance: 0n },
  }));
  await suite.moves("withdraw", vault, async () => ({
    result: await withdraw(vault, units(5), [units(5)], user),
    expected: { idle: [-units(2)], invested: [-units(3)], tolerance: 0n },
  }));
}
