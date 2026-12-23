import {
  Account,
  Keypair,
  rpc,
  scValToNative,
  SorobanDataBuilder,
  Transaction,
  TransactionBuilder,
  xdr,
} from "@stellar/stellar-sdk";
import { DRY_RUN, VERBOSE } from "./cli.js";
import { config } from "./env_config.js";
import { submitThroughRelayer, usesRelayer } from "./relayer.js";

const loadedConfig = config();
const { network } = loadedConfig;

/** Highest inclusion fee we bid, in stroops. The network charges the market rate, not the bid. */
const INCLUSION_FEE = "100000";
/** Seconds a transaction stays valid. The relayer rejects anything above 30. */
const VALID_FOR = usesRelayer ? 30 : 120;

export interface TransactionBudget {
  instructions: number;
  readBytes: number;
  writeBytes: number;
}

export type SimulationResult = rpc.Api.SimulateTransactionSuccessResponse & {
  result: rpc.Api.SimulateHostFunctionResult;
};

export interface SentResult {
  status: "SUCCESS" | "DRY_RUN";
  hash: string;
  returnValue: xdr.ScVal;
  budget: TransactionBudget;
}

/** A contract call that did not go through, whatever the stage it failed at. */
export class TransactionError extends Error {
  /** `N` in `Error(Contract, #N)`, when a contract rejected the call. */
  readonly code?: number;
  constructor(
    readonly stage: "simulation" | "authorization" | "submission" | "execution",
    detail: string,
    readonly hash?: string,
    /** Address whose signature the call needs, for `authorization` failures. */
    readonly requiredSigner?: string
  ) {
    super(`${stage} failed${hash ? ` (tx ${hash})` : ""}: ${detail}`);
    this.name = "TransactionError";
    const match = detail.match(/Error\(Contract, #(\d+)\)/);
    if (match) this.code = Number(match[1]);
  }
}

/** Ledger of the last transaction this process saw succeed. */
let lastLedger = 0;

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

const toJson = (value: unknown) =>
  JSON.stringify(value, (_key, v) =>
    typeof v === "bigint" ? v.toString() : v instanceof Uint8Array ? Buffer.from(v).toString("hex") : v
  );

/** The result code plus the first error the host reported, which is the actual cause. */
function describeFailure(response: rpc.Api.GetFailedTransactionResponse): string {
  for (const diagnostic of response.diagnosticEventsXdr ?? []) {
    try {
      const { topics, data } = diagnostic.event.body.value;
      if (scValToNative(topics[0]) !== "error") continue;
      const error = topics[1] ? scValToNative(topics[1]) : undefined;
      const code = error?.type === "contract" ? `Error(Contract, #${error.code}) ` : "";
      return `${code}${toJson(scValToNative(data))}`;
    } catch {
      // Not every diagnostic event decodes; the result code below still says what failed.
    }
  }
  return toJson(response.resultXdr);
}

export async function createTxBuilder(source: Keypair): Promise<TransactionBuilder> {
  let account: Account;
  try {
    account = await loadedConfig.rpc.getAccount(source.publicKey());
  } catch (error) {
    // Simulation does not check the source account, so a dry run works without a funded key.
    if (!DRY_RUN) {
      throw new Error(`Cannot load account ${source.publicKey()} on ${network}: ${(error as Error).message}`);
    }
    account = new Account(source.publicKey(), "0");
  }
  return newBuilder(account);
}

const newBuilder = (account: Account) =>
  new TransactionBuilder(account, {
    fee: INCLUSION_FEE,
    networkPassphrase: loadedConfig.passphrase,
  }).setTimeout(VALID_FOR);

/** Simulates `operation` without sending it. Works with any source account, funded or not. */
export async function read(operation: xdr.Operation, source = Keypair.random()): Promise<SimulationResult> {
  const account = new Account(source.publicKey(), "0");
  return simulate(newBuilder(account).addOperation(operation).build());
}

/** Simulates, signs, sends and waits. Resolves only if the transaction succeeded. */
export async function invoke(operation: xdr.Operation, source: Keypair): Promise<SentResult> {
  const tx = (await createTxBuilder(source)).addOperation(operation).build();
  return send(tx, await simulate(tx), source);
}

/** Signs and sends classic operations (trustlines, payments), which are not simulated. */
export async function sendClassic(operations: xdr.Operation[], source: Keypair): Promise<string> {
  const builder = await createTxBuilder(source);
  operations.forEach((operation) => builder.addOperation(operation));
  const tx = builder.build();
  if (DRY_RUN) return "";
  tx.sign(source);
  return submitAndWait(tx).then(({ hash }) => hash);
}

async function simulate(tx: Transaction): Promise<SimulationResult> {
  if (VERBOSE) console.log("Transaction:", tx.toXdr());
  let simulation = await loadedConfig.rpc.simulateTransaction(tx);
  // Behind one URL there are several nodes, and one may not have our last transaction yet.
  for (let attempt = 0; simulation.latestLedger < lastLedger && attempt < 10; attempt++) {
    await sleep(1000);
    simulation = await loadedConfig.rpc.simulateTransaction(tx);
  }
  if (rpc.Api.isSimulationError(simulation)) {
    throw new TransactionError("simulation", VERBOSE ? simulation.error : simulation.error.split("\n")[0]);
  }
  if (rpc.Api.isSimulationRestore(simulation)) {
    throw new TransactionError("simulation", "a ledger entry this call needs is archived and must be restored first");
  }
  return simulation as SimulationResult;
}

/** Fails before paying for a transaction that needs a signature we do not have. */
function assertOnlySourceAuth(simulation: SimulationResult) {
  for (const { credentials } of simulation.result?.auth ?? []) {
    if (credentials.type === "sorobanCredentialsSourceAccount") continue;
    const signer =
      credentials.type === "sorobanCredentialsAddress"
        ? credentials.address.address
        : credentials.type === "sorobanCredentialsAddressV2"
          ? credentials.addressV2.address
          : undefined;
    const address = signer ? String(scValToNative(xdr.ScVal.scvAddress(signer))) : "another account";
    throw new TransactionError("authorization", `the call needs the signature of ${address}`, undefined, address);
  }
}

async function send(tx: Transaction, simulation: SimulationResult, source: Keypair): Promise<SentResult> {
  assertOnlySourceAuth(simulation);

  // Headroom for state that moves between simulation and inclusion.
  const { instructions, diskReadBytes, writeBytes } = simulation.transactionData.build().resources;
  const resourceFee = Math.ceil(Number(simulation.minResourceFee) * 1.2);
  const budget = { instructions, readBytes: diskReadBytes, writeBytes };
  if (DRY_RUN) {
    console.log(`  simulated: ${toJson(budget)}, resource fee ${Number(simulation.minResourceFee) / 1e7} XLM`);
    return { status: "DRY_RUN", hash: "", returnValue: simulation.result.retval, budget };
  }

  const data = new SorobanDataBuilder(simulation.transactionData.build())
    .setResources(instructions === 0 ? 0 : Math.ceil(instructions * 1.15), diskReadBytes, writeBytes)
    .setResourceFee(resourceFee.toString())
    .build();
  simulation.minResourceFee = resourceFee.toString();
  const signed = rpc.assembleTransaction(tx, simulation).setSorobanData(data).build();
  signed.sign(source);

  const { hash, response } = await submitAndWait(signed);
  return { status: "SUCCESS", hash, returnValue: response.returnValue ?? xdr.ScVal.scvVoid(), budget };
}

/** Hands a signed transaction to the network and resolves once it succeeded. */
export async function submitAndWait(signed: Transaction) {
  let hash = Buffer.from(signed.hash()).toString("hex");
  const relayedHash = usesRelayer ? await submitThroughRelayer(signed) : undefined;
  if (relayedHash) hash = relayedHash;
  else await submitDirectly(signed, hash);

  // A transaction somebody else built, like the faucet's, may never expire: give up on it anyway.
  const expiry = Number(signed.timeBounds?.maxTime ?? 0) || Date.now() / 1000 + VALID_FOR;
  const response = await waitForTransaction(hash, expiry);
  if (response.status !== rpc.Api.GetTransactionStatus.SUCCESS) {
    throw new TransactionError("execution", describeFailure(response), hash);
  }
  lastLedger = Math.max(lastLedger, response.ledger);
  if (VERBOSE) console.log("Transaction succeeded:", hash);
  return { hash, response };
}

async function submitDirectly(signed: Transaction, hash: string) {
  for (let attempt = 1; ; attempt++) {
    const response = await loadedConfig.rpc.sendTransaction(signed);
    if (response.status === "PENDING" || response.status === "DUPLICATE") return;
    if (response.status === "ERROR" || attempt === 5) {
      throw new TransactionError("submission", `${response.status} ${toJson(response.errorResult) ?? ""}`, hash);
    }
    await sleep(2000 * attempt);
  }
}

/** Polls until the transaction lands or its time bound has passed, after which it never can. */
async function waitForTransaction(hash: string, maxTime: number) {
  for (;;) {
    let response: rpc.Api.GetTransactionResponse | undefined;
    try {
      response = await loadedConfig.rpc.getTransaction(hash);
    } catch (error) {
      if (VERBOSE) console.log("getTransaction failed, retrying:", (error as Error).message);
    }
    if (response && response.status !== rpc.Api.GetTransactionStatus.NOT_FOUND) return response;
    if (Date.now() / 1000 > maxTime + 30) {
      throw new TransactionError("submission", "the transaction expired without being included", hash);
    }
    await sleep(1500);
  }
}

/** Unix time in seconds, the unit the Soroswap router compares deadlines against. */
export const deadlineInOneHour = () => BigInt(Math.floor(Date.now() / 1000) + 3600);
