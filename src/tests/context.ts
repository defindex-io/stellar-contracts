/**
 * What every on-chain test starts from: fresh accounts, and a vault created by the factory.
 */
import { Address, Asset, Keypair, Operation } from "@stellar/stellar-sdk";
import { AddressBook } from "../utils/address_book.js";
import { ensureTrustline, readContract } from "../utils/contract.js";
import { strategyKey } from "../utils/deploy_tools.js";
import { config } from "../utils/env_config.js";
import { sendClassic } from "../utils/tx.js";
import { createVault, getManagedFunds, VaultAsset } from "../utils/vault.js";
import { Suite } from "./harness.js";

/** Whole units to stroops. */
export const units = (amount: number) => BigInt(Math.round(amount * 1e7));

/** Accounts of one test. They are new on every run, so tests do not wait for each other. */
export interface Actors {
  /** Holds every vault role except fee receiver. */
  admin: Keypair;
  user: Keypair;
  /** Has no role and no shares. */
  stranger: Keypair;
}

export interface Context extends Actors {
  suite: Suite;
  addressBook: AddressBook;
}

const loadedConfig = config();

/** Creates the accounts of a test. `usdc` whole units come from TEST_USER. */
export async function createActors(usdc = 0): Promise<Actors> {
  const actors = { admin: Keypair.random(), user: Keypair.random(), stranger: Keypair.random() };
  const { rpc, friendbot, external } = loadedConfig;
  await Promise.all(Object.values(actors).map((account) => rpc.requestAirdrop(account.publicKey(), friendbot)));
  if (usdc > 0) {
    await ensureTrustline(external.usdc, actors.user);
    const [code, issuer] = (await readContract<string>(external.usdc, "name")).split(":");
    const payment = { destination: actors.user.publicKey(), asset: new Asset(code, issuer), amount: String(usdc) };
    await sendClassic([Operation.payment(payment)], loadedConfig.getUser("TEST_USER"));
  }
  return actors;
}

/** A vault asset invested in `strategies` copies of its Blend test strategy. */
export const blendAsset = (addressBook: AddressBook, symbol: "xlm" | "usdc", strategies: number): VaultAsset => ({
  address: symbol === "xlm" ? loadedConfig.xlm : loadedConfig.external.usdc,
  strategies: Array.from({ length: strategies }, (_, i) => ({
    name: `${symbol} Blend ${i}`,
    address: addressBook.getContractId(strategyKey(symbol, i)),
    paused: false,
  })),
});

// Vaults are created one at a time, because the factory numbers them.
let lastCreation: Promise<unknown> = Promise.resolve();

/** Creates the vault under test. Without one there is nothing to test, so it throws. */
export async function createTestVault({ suite, addressBook, admin }: Context, assets: VaultAsset[]): Promise<string> {
  let vault = "";
  const role = admin.publicKey();
  const create = lastCreation.then(() =>
    suite.step("create the vault", async () => {
      const settings = {
        emergencyManager: role,
        feeReceiver: role,
        manager: role,
        rebalanceManager: role,
        feeBps: 100,
        name: "Test Vault",
        symbol: "TSTV",
        upgradable: true,
      };
      const created = await createVault(addressBook.getContractId("defindex_factory"), assets, settings, admin);
      vault = created.address;
      const funds = await getManagedFunds(vault);
      if (funds.some((asset, i) => asset.asset !== assets[i].address || asset.total_amount !== 0n)) {
        throw new Error("the new vault does not have the requested assets, empty");
      }
      return created;
    })
  );
  lastCreation = create;
  if (!(await create)) throw new Error(`${suite.name}: the vault was not created`);
  console.log(`   [${suite.name}] vault ${vault}`);
  return vault;
}

/** Any valid contract address that is not a strategy of the vault. */
export const unknownStrategy = () => new Address(loadedConfig.external.blnd_token).toString();
