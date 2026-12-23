/**
 * Copies what this checkout deployed into the checked-in address book, which SDKs and apps read.
 *
 *   yarn publish-addresses <network> [key...] [--replace]
 *
 * Entries already published stay as they are unless you pass --replace. Test strategies, such as
 * xlm_blend_strategy_0, are never published. Sends no transaction.
 *
 * Reads:  .soroban/<network>.contracts.json
 * Writes: public/<network>.contracts.json. Review it with git diff.
 */
import { AddressBook } from "./utils/address_book.js";
import { DRY_RUN, hasFlag, positionals, runScript } from "./utils/cli.js";
import { config } from "./utils/env_config.js";

/** Copies left by the on-chain tests, such as `xlm_blend_strategy_0`. */
const isTestStrategy = (key: string) => /_strategy_\d+$/.test(key);

await runScript(async () => {
  const { network } = config();
  const only = positionals.slice(1);
  const local = AddressBook.loadFromFile(network);
  const published = AddressBook.loadFromFile(network, "public");
  let changes = 0;

  const merge = (kind: "ids" | "hashes") => {
    for (const [key, value] of Object.entries(local[kind])) {
      const current = published[kind][key];
      if (current === value || isTestStrategy(key) || (only.length > 0 && !only.includes(key))) continue;
      if (current && !hasFlag("replace")) {
        console.log(`kept     ${key}: ${current} (local is ${value}, pass --replace to publish it)`);
        continue;
      }
      published[kind][key] = value;
      changes++;
      console.log(`${current ? "replaced" : "added   "} ${key}: ${value}`);
    }
  };
  merge("ids");
  merge("hashes");

  if (changes > 0 && !DRY_RUN) published.writeToFile();
  console.log(changes > 0 ? `${changes} changes in public/${network}.contracts.json. Review them with git diff.` : "Nothing to publish.");
});
