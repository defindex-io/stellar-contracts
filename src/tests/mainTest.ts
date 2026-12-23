/**
 * Runs the on-chain tests against testnet.
 *
 *   yarn test testnet -a          all of them, at the same time
 *   yarn test testnet -taos -bs   only some
 *
 * Each test creates its own accounts and vault, checks every step against the balances on the network
 * and prints a table with the resources it used. Exits with 1 if anything failed. What each test
 * covers is in src/README.md.
 *
 * Needs: `yarn setup-testnet testnet`, once.
 */
import { AddressBook } from "../utils/address_book.js";
import { DRY_RUN, positionals, runScript } from "../utils/cli.js";
import { config } from "../utils/env_config.js";
import { Context, createActors } from "./context.js";
import { Suite } from "./harness.js";
import { blendStrategy, hodlVault } from "./strategies.js";
import {
  oneAssetOneStrategy,
  oneAssetTwoStrategies,
  twoAssetsOneStrategy,
  twoAssetsTwoStrategies,
} from "./vault/flows.js";
import { rolesAndUpgrade } from "./vault/governance.js";

interface Test {
  flag: string;
  name: string;
  /** USDC the test spends, taken from TEST_USER. */
  usdc?: number;
  run: (context: Context) => Promise<void>;
}

const TESTS: Test[] = [
  { flag: "-oaos", name: "one asset, one strategy", run: oneAssetOneStrategy },
  { flag: "-oats", name: "one asset, two strategies", run: oneAssetTwoStrategies },
  { flag: "-taos", name: "two assets, one strategy", usdc: 30, run: twoAssetsOneStrategy },
  { flag: "-tats", name: "two assets, two strategies", usdc: 30, run: twoAssetsTwoStrategies },
  { flag: "-gov", name: "roles and upgrade", run: rolesAndUpgrade },
  { flag: "-bs", name: "Blend strategy", run: blendStrategy },
  { flag: "-hodl", name: "hodl vault", run: hodlVault },
];

const HELP = `Usage: yarn test testnet <flag...>

  -a      all tests
${TESTS.map(({ flag, name }) => `  ${flag.padEnd(7)} ${name}`).join("\n")}

Run 'yarn setup-testnet testnet' once before the first test.`;

await runScript(async () => {
  const flags = positionals.slice(1);
  if (flags.length === 0 || flags.includes("-h")) return console.log(HELP);
  const unknown = flags.filter((flag) => flag !== "-a" && !TESTS.some((test) => test.flag === flag));
  if (unknown.length > 0) throw new Error(`Unknown test ${unknown.join(", ")}\n\n${HELP}`);

  const { network } = config();
  if (network !== "testnet") throw new Error("These tests create vaults and move funds: they only run on testnet");
  if (DRY_RUN) throw new Error("Tests have no dry run: each step needs the previous one on the network");

  const addressBook = AddressBook.loadFromFile(network);
  const selected = TESTS.filter(({ flag }) => flags.includes("-a") || flags.includes(flag));

  // One after the other: the USDC payments all come from the same account.
  const contexts: Context[] = [];
  for (const { name, usdc } of selected) {
    contexts.push({ suite: new Suite(name), addressBook, ...(await createActors(usdc)) });
  }

  const outcomes = await Promise.allSettled(selected.map(({ run }, i) => run(contexts[i])));

  let failed = 0;
  outcomes.forEach((outcome, i) => {
    const { suite } = contexts[i];
    suite.print();
    failed += suite.failed;
    if (outcome.status === "rejected") {
      console.log(`${suite.name} stopped early: ${outcome.reason?.message ?? outcome.reason}`);
      failed++;
    }
  });
  for (const { suite } of contexts) {
    for (const row of suite.rows.filter(({ ok }) => !ok)) console.log(`❌ [${suite.name}] ${row.step}: ${row.detail}`);
  }
  if (failed > 0) throw new Error(`${failed} failures`);
  console.log("All tests passed");
});
