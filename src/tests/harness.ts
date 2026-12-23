/**
 * Assertions of the on-chain tests. A step passes only if what it claims is checked on the network:
 *
 *   step     the transaction succeeds, and so do the assertions inside
 *   moves    a vault transaction moved idle and invested funds by exactly the expected amounts
 *   rejects  the call fails for the expected reason; it is a failure if it succeeds or fails otherwise
 */
import { SentResult, TransactionBudget, TransactionError } from "../utils/tx.js";
import { getManagedFunds, TotalManagedFunds } from "../utils/vault.js";

/** Stroops a balance may be off by: interest accrued between two reads, and rounding. */
const TOLERANCE = 1_000n;

interface Row extends Partial<TransactionBudget> {
  step: string;
  ok: boolean;
  detail: string;
}

/** Why a call must be rejected: one of these contract errors, or a missing signature. */
export type Rejection = { code: number[] } | { signer: string };

/** Change a step must cause, one entry per vault asset. What is left out must not change. */
export interface ExpectedChange {
  idle?: bigint[];
  /** Total per asset. */
  invested?: bigint[];
  /** Per asset and strategy, when the split matters. */
  strategies?: bigint[][];
  /** Replaces the default tolerance, for swaps. */
  tolerance?: bigint;
}

/** Runs the steps of one test and remembers which failed. A failed step does not stop the next. */
export class Suite {
  readonly rows: Row[] = [];

  constructor(readonly name: string) {}

  get failed(): number {
    return this.rows.filter((row) => !row.ok).length;
  }

  private record(row: Row) {
    this.rows.push(row);
    console.log(`${row.ok ? "✅" : "❌"} [${this.name}] ${row.step}${row.ok ? "" : `: ${row.detail}`}`);
  }

  /** Passes if `run` does not throw. */
  async step(step: string, run: () => Promise<SentResult | void>): Promise<boolean> {
    try {
      const result = await run();
      this.record({ step, ok: true, detail: result?.hash ?? "", ...result?.budget });
      return true;
    } catch (error) {
      this.record({ step, ok: false, detail: (error as Error).message });
      return false;
    }
  }

  /** Passes only if `run` is rejected for the expected reason. */
  async rejects(step: string, expected: Rejection, run: () => Promise<unknown>) {
    const wanted = "code" in expected ? `error ${expected.code.join(" or ")}` : `missing signature of ${expected.signer}`;
    try {
      await run();
    } catch (error) {
      const matches =
        error instanceof TransactionError &&
        ("code" in expected
          ? error.code !== undefined && expected.code.includes(error.code)
          : error.requiredSigner === expected.signer);
      const detail = matches ? wanted : `expected ${wanted}, got: ${(error as Error).message}`;
      return this.record({ step: `rejects ${step}`, ok: matches, detail });
    }
    this.record({ step: `rejects ${step}`, ok: false, detail: `expected ${wanted}, but it succeeded` });
  }

  /** Runs a transaction on a vault and checks how it moved the vault's funds. */
  async moves(
    step: string,
    vault: string,
    run: (before: TotalManagedFunds[]) => Promise<{ result: SentResult; expected: ExpectedChange }>
  ) {
    await this.step(step, async () => {
      const before = await getManagedFunds(vault);
      const { result, expected } = await run(before);
      assertChange(before, await getManagedFunds(vault), expected);
      return result;
    });
  }

  print() {
    console.log(`\n${this.name}: ${this.rows.length - this.failed} passed, ${this.failed} failed`);
    console.table(
      this.rows.map(({ step, ok, instructions, readBytes, writeBytes }) => ({
        step,
        result: ok ? "ok" : "FAILED",
        instructions: instructions ?? "",
        readBytes: readBytes ?? "",
        writeBytes: writeBytes ?? "",
      }))
    );
  }
}

export function assert(condition: boolean, message: string): asserts condition {
  if (!condition) throw new Error(message);
}

export function assertClose(actual: bigint, expected: bigint, what: string, tolerance = TOLERANCE) {
  const difference = actual > expected ? actual - expected : expected - actual;
  assert(difference <= tolerance, `${what} is ${actual}, expected ${expected} (tolerance ${tolerance})`);
}

function assertChange(before: TotalManagedFunds[], after: TotalManagedFunds[], expected: ExpectedChange) {
  before.forEach((asset, i) => {
    const { tolerance } = expected;
    const strategies = expected.strategies?.[i];
    const invested = expected.invested?.[i] ?? strategies?.reduce((sum, amount) => sum + amount, 0n) ?? 0n;
    assertClose(after[i].idle_amount, asset.idle_amount + (expected.idle?.[i] ?? 0n), `idle[${i}]`, tolerance);
    assertClose(after[i].invested_amount, asset.invested_amount + invested, `invested[${i}]`);
    assert(
      after[i].total_amount === after[i].idle_amount + after[i].invested_amount,
      `total[${i}] is not idle plus invested`
    );
    strategies?.forEach((change, j) => {
      const amount = asset.strategy_allocations[j].amount + change;
      assertClose(after[i].strategy_allocations[j].amount, amount, `strategy[${i}][${j}]`);
    });
  });
}
