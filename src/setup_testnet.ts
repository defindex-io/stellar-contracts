/**
 * Prepares everything the testnet tests need. Safe to run again: it only does what is missing.
 *
 *   yarn setup-testnet testnet
 *
 * 1. Creates the keys missing from `.env` (deployer, keeper, test user) and funds them.
 * 2. Gives TEST_USER the USDC of the Blend testnet pool, which has no faucet of its own: it claims
 *    BLND from the Blend faucet and swaps it in the BLND/USDC pool.
 * 3. Deploys the factory and the strategies the tests use, from the WASM built by `make build`.
 */
import { Address, Keypair, nativeToScVal, Networks, Transaction, TransactionBuilder } from "@stellar/stellar-sdk";
import { chmodSync, existsSync, readFileSync, writeFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { AddressBook } from "./utils/address_book.js";
import { DRY_RUN, runScript } from "./utils/cli.js";
import {
  callContract,
  ensureFunded,
  ensureTrustline,
  getContractWasmHash,
  getTokenBalance,
  hashLocalWasm,
} from "./utils/contract.js";
import { defaultKeeper, deployTestStrategies, Strategy, strategyKey } from "./utils/deploy_tools.js";
import { config, ENV_FILE, REPO_ROOT } from "./utils/env_config.js";
import { submitAndWait } from "./utils/tx.js";

const KEYS = ["DEPLOYER_SECRET_KEY", "BLEND_KEEPER_SECRET_KEY", "TEST_USER"];
/** Enough for several runs of every test: one run of all of them spends 60. */
const USDC_WANTED = 200_0000000n;
/** The faucet behind the button of https://testnet.blend.capital */
const BLEND_FAUCET = "https://ewqw4hx7oa.execute-api.us-east-1.amazonaws.com/getAssets";
const NO_LIMIT = 2n ** 127n - 1n;

const TEST_STRATEGIES: { asset: string; strategy: Strategy; quantity: number }[] = [
  { asset: "xlm", strategy: "blend", quantity: 2 },
  { asset: "usdc", strategy: "blend", quantity: 2 },
  { asset: "xlm", strategy: "hodl", quantity: 1 },
];

/** Adds the missing keys to `.env` without touching the values already there. */
function createMissingKeys() {
  let content = existsSync(ENV_FILE) ? readFileSync(ENV_FILE, "utf8") : readFileSync(`${REPO_ROOT}.env.example`, "utf8");
  for (const name of KEYS.filter((key) => !process.env[key])) {
    const account = Keypair.random();
    const line = `${name}=${account.secret()}`;
    const existing = new RegExp(`^${name}=.*$`, "m");
    content = existing.test(content) ? content.replace(existing, line) : `${content.trimEnd()}\n${line}\n`;
    process.env[name] = account.secret();
    console.log(`Created ${name} in .env: ${account.publicKey()}`);
  }
  writeFileSync(ENV_FILE, content);
  chmodSync(ENV_FILE, 0o600);
}

/**
 * Tops up TEST_USER with USDC. The faucet only gives an account the assets it has no trustline for,
 * so it pays each account once. A throwaway account claims BLND, swaps it and forwards the USDC,
 * which works no matter what TEST_USER already holds.
 */
async function getUsdc(user: Keypair) {
  const { external } = config();
  await ensureTrustline(external.usdc, user);
  const balance = await getTokenBalance(external.usdc, user.publicKey());
  if (balance >= USDC_WANTED) return console.log(`TEST_USER has ${Number(balance) / 1e7} USDC`);

  const collector = Keypair.random();
  const owner = collector.publicKey();
  await ensureFunded(owner);
  const response = await fetch(`${BLEND_FAUCET}?userId=${owner}`);
  const envelope = (await response.text()).replace(/^"|"$/g, "");
  if (!response.ok) throw new Error(`The Blend faucet answered ${response.status}: ${envelope.slice(0, 200)}`);
  const claim = TransactionBuilder.fromXdr(envelope, Networks.TESTNET) as Transaction;
  claim.sign(collector);
  await submitAndWait(claim);

  const address = (value: string) => new Address(value).toScVal();
  const i128 = (value: bigint) => nativeToScVal(value, { type: "i128" });
  await ensureTrustline(external.usdc, collector);
  const blnd = await getTokenBalance(external.blnd_token, owner);
  const swap = [address(external.blnd_token), i128(blnd), address(external.usdc), i128(0n), i128(NO_LIMIT), address(owner)];
  await callContract(external.blnd_usdc_pool!, "swap_exact_amount_in", swap, collector);
  const received = await getTokenBalance(external.usdc, owner);
  await callContract(external.usdc, "transfer", [address(owner), address(user.publicKey()), i128(received)], collector);

  const total = await getTokenBalance(external.usdc, user.publicKey());
  if (total < USDC_WANTED) throw new Error(`Only got ${Number(received) / 1e7} USDC for ${Number(blnd) / 1e7} BLND. Run it again to add more.`);
  console.log(`TEST_USER has ${Number(total) / 1e7} USDC`);
}

/** Whether the contract recorded under `key` still exists and runs the code built here. */
async function isCurrent(addressBook: AddressBook, key: string, wasmKey: string): Promise<boolean> {
  if (!addressBook.ids[key]) return false;
  try {
    return (await getContractWasmHash(addressBook.ids[key])) === hashLocalWasm(wasmKey);
  } catch {
    return false; // Testnet was reset.
  }
}

await runScript(async () => {
  const loadedConfig = config();
  if (loadedConfig.network !== "testnet") throw new Error("This script creates keys and test contracts: it only runs on testnet");
  if (DRY_RUN) throw new Error("setup-testnet has no dry run");
  createMissingKeys();
  const { admin } = loadedConfig;
  for (const name of KEYS) await ensureFunded(loadedConfig.getUser(name).publicKey());
  await getUsdc(loadedConfig.getUser("TEST_USER"));

  if (!(await isCurrent(AddressBook.loadFromFile("testnet"), "defindex_factory", "defindex_factory"))) {
    const { status } = spawnSync("yarn", ["--silent", "deploy-factory", "testnet"], { cwd: REPO_ROOT, stdio: "inherit" });
    if (status !== 0) throw new Error("deploy-factory failed");
  }
  for (const { asset, strategy, quantity } of TEST_STRATEGIES) {
    const addressBook = AddressBook.loadFromFile("testnet");
    const keys = Array.from({ length: quantity }, (_, i) => strategyKey(asset, i, strategy));
    const current = await Promise.all(keys.map((key) => isCurrent(addressBook, key, `${strategy}_strategy`)));
    if (current.every(Boolean)) console.log(`${keys.join(", ")}: already deployed`);
    else await deployTestStrategies(asset, strategy, quantity, admin);
  }
  console.log(`Ready. Blend keeper: ${defaultKeeper()}. Now run: yarn test testnet -a`);
});
