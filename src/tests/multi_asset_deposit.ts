import { Contract, Keypair, nativeToScVal, Operation, scValToNative, xdr } from "@stellar/stellar-sdk";
import { invoke, read, SentResult } from "../utils/tx.js";
import { DepositOptions, encodeDeposit } from "../utils/vault.js";

/** Stroops authorized above and below the simulated amount. */
const DRIFT = 25n;

/**
 * Deposits into a vault with several assets. The vault sets the amount of each asset when the
 * deposit executes, so this authorizes a small range around the simulated amounts.
 *
 * Test helper: an application should authorize a single amount.
 */
export async function depositSeveralAssets(
  vault: string,
  amounts: bigint[],
  user: Keypair,
  options?: DepositOptions
): Promise<SentResult> {
  const args = encodeDeposit(amounts, user.publicKey(), options);
  const { result } = await read(new Contract(vault).call("deposit", ...args), user);
  return invoke(
    Operation.invokeContractFunction({ contract: vault, function: "deposit", args, auth: result.auth.map(addNeighbours) }),
    user
  );
}

function addNeighbours(entry: xdr.SorobanAuthorizationEntry): xdr.SorobanAuthorizationEntry {
  const { credentials, rootInvocation } = entry;
  return new xdr.SorobanAuthorizationEntry({
    credentials,
    rootInvocation: new xdr.SorobanAuthorizedInvocation({
      function: rootInvocation.function,
      subInvocations: rootInvocation.subInvocations.flatMap(neighbours),
    }),
  });
}

function neighbours(transfer: xdr.SorobanAuthorizedInvocation): xdr.SorobanAuthorizedInvocation[] {
  if (transfer.function.type !== "sorobanAuthorizedFunctionTypeContractFn") return [transfer];
  const { contractAddress, functionName, args } = transfer.function.contractFn;
  const [from, to, amount] = args;
  const signed: bigint = scValToNative(amount);
  const result = [transfer];
  for (let offset = -DRIFT; offset <= DRIFT; offset++) {
    if (offset === 0n || signed + offset <= 0n) continue;
    const other = nativeToScVal(signed + offset, { type: "i128" });
    result.push(
      new xdr.SorobanAuthorizedInvocation({
        function: xdr.SorobanAuthorizedFunction.sorobanAuthorizedFunctionTypeContractFn(
          new xdr.InvokeContractArgs({ contractAddress, functionName, args: [from, to, other] })
        ),
        subInvocations: [],
      })
    );
  }
  return result;
}
