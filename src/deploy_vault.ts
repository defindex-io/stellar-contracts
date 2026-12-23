/**
 * Creates a vault of one asset and one strategy through the factory.
 *
 *   yarn deploy-vault <network> <asset> [strategy key or address] [--not-upgradable]
 *
 * The strategy defaults to the first test strategy of the asset, `<asset>_blend_strategy_0`. On
 * mainnet it is required, and keys are looked up in `public/`.
 *
 * Needs:  DEPLOYER_SECRET_KEY and a deployed factory and strategy.
 * Reads:  roles, name, symbol and fee from configs.json. Assets and strategies can never be changed
 *         after creation; roles can, by the manager.
 * Writes: <asset>_paltalabs_vault in .soroban/<network>.contracts.json.
 * Mainnet only simulates unless you pass --send.
 */
import { StrKey } from "@stellar/stellar-sdk";
import { AddressBook } from "./utils/address_book.js";
import { DRY_RUN, hasFlag, positionals, runScript } from "./utils/cli.js";
import { ensureFunded, explorerLink, readContract } from "./utils/contract.js";
import { resolveAsset, strategyKey } from "./utils/deploy_tools.js";
import { config } from "./utils/env_config.js";
import { createVault } from "./utils/vault.js";

await runScript(async () => {
  const { network, admin, settings } = config();
  const [, symbol, chosen] = positionals;
  const asset = resolveAsset(symbol);
  const mainnet = network === "mainnet";
  if (mainnet && !chosen) throw new Error("Pass the strategy: a key of public/mainnet.contracts.json or an address");

  const deployments = AddressBook.loadFromFile(network, mainnet ? "public" : ".soroban");
  const name = chosen ?? strategyKey(symbol);
  const strategy = StrKey.isValidContract(name) ? name : deployments.getContractId(name);
  // Check that the strategy manages the asset before creating the vault.
  const strategyAsset = await readContract<string>(strategy, "asset");
  if (strategyAsset !== asset) throw new Error(`${name} manages ${strategyAsset}, not ${symbol}`);

  const vault = {
    emergencyManager: settings.vault_emergency_manager,
    feeReceiver: settings.vault_fee_receiver,
    manager: settings.vault_manager,
    rebalanceManager: settings.vault_rebalance_manager,
    feeBps: Number(settings.vault_fee),
    name: settings.vault_name,
    symbol: settings.vault_symbol,
    upgradable: !hasFlag("not-upgradable"),
  };
  console.log(`Vault on ${network}`);
  console.table({ factory: deployments.getContractId("defindex_factory"), asset, strategy, ...vault });

  await ensureFunded(admin.publicKey());
  const strategies = [{ name: `${symbol.toUpperCase()} Blend Strategy`, address: strategy, paused: false }];
  const { address } = await createVault(deployments.getContractId("defindex_factory"), [{ address: asset, strategies }], vault, admin);
  if (DRY_RUN) return console.log("The vault would be created.");

  const addressBook = AddressBook.loadFromFile(network);
  addressBook.setContractId(`${symbol.toLowerCase()}_paltalabs_vault`, address);
  addressBook.writeToFile();
  console.log(`${address}\n  ${explorerLink(address)}`);
});
