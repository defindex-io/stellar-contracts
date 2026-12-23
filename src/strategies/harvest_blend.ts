/**
 * Harvests a Blend strategy: claims its BLND, sells it on Soroswap and reinvests the result.
 *
 *   yarn harvest-blend <network> <strategy key or address> <minimum output, in stroops of the asset>
 *
 * Needs: BLEND_KEEPER_SECRET_KEY, the keeper the strategy was deployed with.
 * Mainnet only simulates unless you pass --send.
 */
import { Address, xdr } from "@stellar/stellar-sdk";
import { AddressBook } from "../utils/address_book.js";
import { positionals, runScript } from "../utils/cli.js";
import { callContract } from "../utils/contract.js";
import { config } from "../utils/env_config.js";

/** `harvest` reads its minimum output as a 16-byte big-endian i128. */
export function encodeMinimumOutput(amount: bigint): xdr.ScVal {
  return xdr.ScVal.scvBytes(Buffer.from(amount.toString(16).padStart(32, "0"), "hex"));
}

if (process.argv[1]?.endsWith("harvest_blend.ts")) {
  await runScript(async () => {
    const loadedConfig = config();
    const { network } = loadedConfig;
    const [, strategy, minimum] = positionals;
    if (!strategy) throw new Error("Pass a strategy key or address");
    if (!/^\d+$/.test(minimum ?? "")) throw new Error("Pass the least amount of the asset to accept for the BLND");
    const folder = network === "mainnet" ? "public" : ".soroban";
    const contractId = /^C[A-Z2-7]{55}$/.test(strategy)
      ? strategy
      : AddressBook.loadFromFile(network, folder).getContractId(strategy);
    const keeper = loadedConfig.getUser("BLEND_KEEPER_SECRET_KEY");
    const args = [new Address(keeper.publicKey()).toScVal(), encodeMinimumOutput(BigInt(minimum))];
    const { hash } = await callContract(contractId, "harvest", args, keeper);
    console.log(`Harvested ${contractId} ${hash}`);
  });
}
