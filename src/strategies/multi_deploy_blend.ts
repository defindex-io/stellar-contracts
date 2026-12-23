/**
 * Same as `deploy-strategies <network> <asset> <quantity> blend`, kept for its old argument order.
 *
 *   yarn multi-deploy-blend <network> <quantity> <asset>
 */
import { positionals, runScript } from "../utils/cli.js";
import { ensureFunded } from "../utils/contract.js";
import { deployTestStrategies, parseQuantity } from "../utils/deploy_tools.js";
import { config } from "../utils/env_config.js";

await runScript(async () => {
  const [, quantity, asset] = positionals;
  const { admin } = config();
  await ensureFunded(admin.publicKey());
  await deployTestStrategies(asset, "blend", parseQuantity(quantity), admin);
});
