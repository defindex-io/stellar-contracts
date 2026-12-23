/**
 * Deploys the Soroswap strategy, a prototype. Not for mainnet.
 *
 *   yarn deploy-adapter <network>
 *
 * Needs:  DEPLOYER_SECRET_KEY and the WASM from `make build`.
 * Writes: soroswap_strategy in .soroban/<network>.contracts.json.
 */
import { Address, xdr } from "@stellar/stellar-sdk";
import { AddressBook } from "./utils/address_book.js";
import { runScript } from "./utils/cli.js";
import { deployContract, ensureFunded, installContract } from "./utils/contract.js";
import { config } from "./utils/env_config.js";

await runScript(async () => {
  const { network, admin, external, xlm } = config();
  if (network === "mainnet") throw new Error("The Soroswap strategy is a prototype: do not deploy it on mainnet");
  await ensureFunded(admin.publicKey());
  const addressBook = AddressBook.loadFromFile(network);
  await installContract("soroswap_strategy", addressBook, admin);
  const initArgs = xdr.ScVal.scvVec([new Address(external.soroswap_router).toScVal()]);
  await deployContract("soroswap_strategy", "soroswap_strategy", addressBook, [new Address(xlm).toScVal(), initArgs], admin);
});
