import { Transaction } from "@stellar/stellar-sdk";
import { positionals } from "./cli.js";
import "./env_config.js"; // loads .env

/**
 * OpenZeppelin Channels, a free relayer that pays the network fee of a transaction we signed.
 * Used for every send when CHANNELS_API_KEY is set. Keys are per network:
 * https://channels.openzeppelin.com/gen and https://channels.openzeppelin.com/testnet/gen
 */
const API_KEY = process.env.CHANNELS_API_KEY;
const URL =
  process.env.CHANNELS_URL ?? `https://channels.openzeppelin.com/${positionals[0] === "mainnet" ? "" : "testnet/"}`;

export const usesRelayer = Boolean(API_KEY) && ["mainnet", "testnet"].includes(positionals[0]);

/**
 * Returns the hash to wait for, or `undefined` when we have to submit and pay ourselves.
 * That only happens when the daily fee quota is used up: any other error is real and surfaces.
 */
export async function submitThroughRelayer(signed: Transaction): Promise<string | undefined> {
  for (let attempt = 1; ; attempt++) {
    let response: Response;
    try {
      response = await fetch(URL, {
        method: "POST",
        headers: { "Content-Type": "application/json", Authorization: `Bearer ${API_KEY}` },
        body: JSON.stringify({ params: { xdr: signed.toXdr() } }),
      });
    } catch {
      // It may have been submitted before the connection dropped. Wait for it instead of resending.
      return Buffer.from(signed.hash()).toString("hex");
    }
    const body: any = await response.json().catch(() => ({}));
    if (body.success) return body.data.hash;
    const code = body.data?.code;
    if (code === "FEE_LIMIT_EXCEEDED") {
      console.log("Relayer fee quota used up, paying the fee ourselves.");
      return undefined;
    }
    if (code === "POOL_CAPACITY" && attempt < 4) {
      await new Promise((resolve) => setTimeout(resolve, 3000));
      continue;
    }
    throw new Error(`Relayer rejected the transaction: ${code ?? response.status} ${body.error ?? ""}`);
  }
}
