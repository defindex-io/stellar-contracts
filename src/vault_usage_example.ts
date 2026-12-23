/**
 * Operates an existing vault by hand: shows its funds, deposits, withdraws, invests or unwinds.
 *
 *   yarn vault-example <network> <vault> <action> ...
 *
 * Run it without arguments after the network to see every action.
 *
 * Needs: TEST_USER to deposit and withdraw. DEPLOYER_SECRET_KEY to invest and unwind, and it must be
 *        the vault's manager or rebalance manager.
 * Mainnet only simulates unless you pass --send.
 */
import { StrKey } from "@stellar/stellar-sdk";
import { AddressBook } from "./utils/address_book.js";
import { positionals, runScript } from "./utils/cli.js";
import { config } from "./utils/env_config.js";
import { deposit, getManagedFunds, getShares, rebalance, withdraw } from "./utils/vault.js";

const USAGE = `yarn vault-example <network> <vault> funds
yarn vault-example <network> <vault> deposit  <amount> [min]
yarn vault-example <network> <vault> withdraw <shares> [min]
yarn vault-example <network> <vault> invest   <amount> <strategy>
yarn vault-example <network> <vault> unwind   <amount> <strategy>

Amounts are in stroops. Vaults and strategies are addresses, or keys of the address book.`;

await runScript(async () => {
  const loadedConfig = config();
  const { network } = loadedConfig;
  const [, vaultName, action, amountText, last] = positionals;
  if (!vaultName || !action) throw new Error(`Usage:\n${USAGE}`);
  const addressBook = AddressBook.loadFromFile(network, network === "mainnet" ? "public" : ".soroban");
  const resolve = (name: string) => (StrKey.isValidContract(name) ? name : addressBook.getContractId(name));
  const vault = resolve(vaultName);

  if (action === "funds") return console.dir(await getManagedFunds(vault), { depth: null });

  if (!/^\d+$/.test(amountText ?? "")) throw new Error(`Usage:\n${USAGE}`);
  const amount = BigInt(amountText);
  const run = async () => {
    switch (action) {
      case "deposit":
        return deposit(vault, [amount], loadedConfig.getUser("TEST_USER"), { min: [BigInt(last ?? amount)] });
      case "withdraw": {
        const user = loadedConfig.getUser("TEST_USER");
        console.log(`Shares owned: ${await getShares(vault, user.publicKey())}`);
        return withdraw(vault, amount, [BigInt(last ?? 0)], user);
      }
      case "invest":
      case "unwind": {
        if (!last) throw new Error(`Usage:\n${USAGE}`);
        const type = action === "invest" ? "Invest" : "Unwind";
        return rebalance(vault, [{ type, strategy: resolve(last), amount }], loadedConfig.admin);
      }
      default:
        throw new Error(`Usage:\n${USAGE}`);
    }
  };
  const { status, hash } = await run();
  console.log(status, hash);
});
