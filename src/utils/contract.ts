import { Address, Asset, Contract, Keypair, Operation, StrKey, hash, scValToNative, xdr } from "@stellar/stellar-sdk";
import { randomBytes } from "node:crypto";
import { readFileSync } from "node:fs";
import { AddressBook } from "./address_book.js";
import { DRY_RUN, hasFlag } from "./cli.js";
import { config, REPO_ROOT } from "./env_config.js";
import { invoke, read, sendClassic, SentResult, TransactionError } from "./tx.js";

const loadedConfig = config();

export const explorerLink = (address: string) =>
  `https://stellar.expert/explorer/${loadedConfig.network === "mainnet" ? "public" : loadedConfig.network}/contract/${address}`;

const readLocalWasm = (wasmKey: string): Buffer => {
  const path = `target/wasm32v1-none/release/${wasmKey}.optimized.wasm`;
  try {
    return readFileSync(REPO_ROOT + path);
  } catch {
    throw new Error(`${path} does not exist. Run 'make build' first.`);
  }
};

/** Hash of the WASM `make build` left in `target/`. */
export const hashLocalWasm = (wasmKey: string) => Buffer.from(hash(readLocalWasm(wasmKey))).toString("hex");

async function isInstalled(wasmHash: Buffer): Promise<boolean> {
  const key = xdr.LedgerKey.contractCode(new xdr.LedgerKeyContractCode({ hash: wasmHash }));
  return (await loadedConfig.rpc.getLedgerEntries(key)).entries.length > 0;
}

/**
 * Makes the WASM of a contract available on the network and records its hash.
 *
 * Mainnet uses the hash published in `public/`. `--new-wasm` uploads the local build instead.
 */
export async function installContract(wasmKey: string, addressBook: AddressBook, source: Keypair): Promise<string> {
  if (loadedConfig.network === "mainnet" && !hasFlag("new-wasm")) {
    const published = AddressBook.loadFromFile("mainnet", "public").getWasmHash(wasmKey);
    if (!(await isInstalled(Buffer.from(published, "hex")))) {
      throw new Error(`The published WASM of ${wasmKey} (${published}) is not on the network`);
    }
    console.log(`${wasmKey}: using the published WASM ${published}`);
    addressBook.setWasmHash(wasmKey, published);
    return published;
  }

  const wasm = readLocalWasm(wasmKey);
  const wasmHash = Buffer.from(hash(wasm));
  const hex = wasmHash.toString("hex");
  if (await isInstalled(wasmHash)) {
    console.log(`${wasmKey}: ${hex} is already installed`);
  } else {
    console.log(`${wasmKey}: installing ${hex}`);
    await invoke(
      Operation.invokeHostFunction({ func: xdr.HostFunction.hostFunctionTypeUploadContractWasm(wasm), auth: [] }),
      source
    );
  }
  addressBook.setWasmHash(wasmKey, hex);
  addressBook.writeToFile();
  return hex;
}

/** Deploys an installed WASM. The address is recorded only once the network confirmed it. */
export async function deployContract(
  contractKey: string,
  wasmKey: string,
  addressBook: AddressBook,
  args: xdr.ScVal[],
  source: Keypair
): Promise<string> {
  const contractIdPreimage = xdr.ContractIdPreimage.contractIdPreimageFromAddress(
    new xdr.ContractIdPreimageFromAddress({
      address: Address.fromString(source.publicKey()).toScAddress(),
      salt: randomBytes(32),
    })
  );
  const wasmHash = Buffer.from(addressBook.getWasmHash(wasmKey), "hex");
  if (DRY_RUN && !(await isInstalled(wasmHash))) {
    console.log(`${contractKey}: would deploy, but it cannot be simulated until ${wasmKey} is installed`);
    return "";
  }
  const { returnValue } = await invoke(
    Operation.invokeHostFunction({
      func: xdr.HostFunction.hostFunctionTypeCreateContractV2(
        new xdr.CreateContractArgsV2({
          contractIdPreimage,
          executable: xdr.ContractExecutable.contractExecutableWasm(wasmHash),
          constructorArgs: args,
        })
      ),
      auth: [],
    }),
    source
  );
  const contractId: string = scValToNative(returnValue);
  if (DRY_RUN) {
    console.log(`${contractKey}: would deploy, the address is assigned when it is sent`);
    return contractId;
  }
  addressBook.setContractId(contractKey, contractId);
  addressBook.writeToFile();
  console.log(`${contractKey}: ${contractId}\n  ${explorerLink(contractId)}`);
  return contractId;
}

/** Calls a contract function and sends it. Throws `TransactionError` unless it succeeded. */
export const callContract = (contractId: string, method: string, params: xdr.ScVal[], source: Keypair): Promise<SentResult> =>
  invoke(new Contract(contractId).call(method, ...params), source);

/** Reads a contract function through a simulation: free, unsigned, nothing is sent. */
export async function readContract<T = unknown>(contractId: string, method: string, params: xdr.ScVal[] = []): Promise<T> {
  const { result } = await read(new Contract(contractId).call(method, ...params));
  return scValToNative(result.retval) as T;
}

/** Errors of the Stellar asset contract for an account, or a trustline, that does not exist. */
const NO_BALANCE = [6, 13];

export async function getTokenBalance(token: string, owner: string): Promise<bigint> {
  try {
    return await readContract<bigint>(token, "balance", [new Address(owner).toScVal()]);
  } catch (error) {
    if (error instanceof TransactionError && NO_BALANCE.includes(error.code!)) return 0n;
    throw error;
  }
}

/** Hash of the WASM a deployed contract is running. */
export async function getContractWasmHash(contractId: string): Promise<string> {
  const { entries } = await loadedConfig.rpc.getLedgerEntries(new Contract(contractId).getFootprint());
  if (entries.length === 0) throw new Error(`${contractId} does not exist on ${loadedConfig.network}`);
  const data = entries[0].val;
  if (data.type === "contractData" && data.contractData.val.type === "scvContractInstance") {
    const { executable } = data.contractData.val.instance;
    if (executable.type === "contractExecutableWasm") return Buffer.from(executable.wasmHash.value).toString("hex");
  }
  throw new Error(`${contractId} is not a WASM contract`);
}

/** Funds an account with friendbot if it does not exist yet. Does nothing on mainnet. */
export async function ensureFunded(publicKey: string) {
  if (loadedConfig.network === "mainnet" || DRY_RUN || StrKey.isValidContract(publicKey)) return;
  try {
    await loadedConfig.rpc.getAccount(publicKey);
  } catch {
    await loadedConfig.rpc.requestAirdrop(publicKey, loadedConfig.friendbot);
    console.log("Funded with friendbot:", publicKey);
  }
}

/** Lets an account hold a classic asset, given the address of the asset's contract. */
export async function ensureTrustline(token: string, owner: Keypair) {
  const [code, issuer] = (await readContract<string>(token, "name")).split(":");
  if (!issuer) return; // XLM
  const { balances } = await loadedConfig.horizonRpc.loadAccount(owner.publicKey());
  const exists = balances.some((line) => "asset_issuer" in line && line.asset_code === code && line.asset_issuer === issuer);
  if (!exists) await sendClassic([Operation.changeTrust({ asset: new Asset(code, issuer) })], owner);
}
