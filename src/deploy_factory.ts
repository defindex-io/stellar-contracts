/**
 * Uploads the vault and factory WASM and deploys a factory, the contract that creates vaults.
 *
 *   yarn deploy-factory <network>
 *
 * Needs:  DEPLOYER_SECRET_KEY, and on testnet the WASM from `make build`. On mainnet it uses the vault
 *         and factory code already published in `public/`, unless you pass --new-wasm.
 * Reads:  factory admin, fee receiver and fee from configs.json.
 * Writes: defindex_factory in .soroban/<network>.contracts.json.
 * Mainnet only simulates unless you pass --send.
 */
import { Address, nativeToScVal, xdr } from "@stellar/stellar-sdk";
import { AddressBook } from "./utils/address_book.js";
import { runScript } from "./utils/cli.js";
import { deployContract, ensureFunded, installContract } from "./utils/contract.js";
import { config } from "./utils/env_config.js";

await runScript(async () => {
  const { network, admin, settings } = config();
  const feeBps = Number(settings.defindex_fee);
  console.log(`Factory on ${network}
  deployer:      ${admin.publicKey()}
  admin:         ${settings.defindex_factory_admin}
  fee receiver:  ${settings.defindex_fee_receiver}
  DeFindex fee:  ${feeBps} bps (${feeBps / 100}% of the vault fee)`);

  await ensureFunded(admin.publicKey());
  await ensureFunded(settings.defindex_fee_receiver);

  const addressBook = AddressBook.loadFromFile(network);
  const vaultHash = await installContract("defindex_vault", addressBook, admin);
  await installContract("defindex_factory", addressBook, admin);

  await deployContract(
    "defindex_factory",
    "defindex_factory",
    addressBook,
    [
      new Address(settings.defindex_factory_admin).toScVal(),
      new Address(settings.defindex_fee_receiver).toScVal(),
      nativeToScVal(feeBps, { type: "u32" }),
      xdr.ScVal.scvBytes(Buffer.from(vaultHash, "hex")),
    ],
    admin
  );
});
