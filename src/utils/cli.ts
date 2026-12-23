/** Command line shared by every script: `<script> <network> [positional...] [--flags]`. */
const argv = process.argv.slice(2);

/** Arguments that are not `--flags`, in order. `positionals[0]` is always the network. */
export const positionals = argv.filter((arg) => !arg.startsWith("--"));

export const hasFlag = (name: string) => argv.includes(`--${name}`);

/**
 * Mainnet only simulates unless `--send` is passed. Every other network sends,
 * unless `--dry-run` is passed.
 */
export const DRY_RUN = hasFlag("dry-run") || (positionals[0] === "mainnet" && !hasFlag("send"));

export const VERBOSE = hasFlag("verbose");

/** Runs a script and exits with 1 if it throws. */
export async function runScript(main: () => Promise<void>) {
  try {
    if (DRY_RUN) console.log("DRY RUN: transactions are simulated, nothing is signed or sent.");
    await main();
    if (DRY_RUN && positionals[0] === "mainnet") console.log("Add --send to execute on mainnet.");
  } catch (error) {
    console.error(error instanceof Error && !VERBOSE ? `Error: ${error.message}` : error);
    process.exitCode = 1;
  }
}
