/**
 * Deploys copies of a strategy for the on-chain tests. Refuses mainnet: use deploy-blend there.
 *
 *   yarn deploy-strategies <network> <asset> [quantity] [blend|hodl|fixed_apr]
 *
 * Needs:  DEPLOYER_SECRET_KEY, TEST_USER holding a little of the asset for the first deposit of the
 *         Blend ones, and the WASM from `make build`. setup-testnet prepares all of it.
 * Writes: <asset>_<strategy>_strategy_<i> in .soroban/<network>.contracts.json.
 */
import { positionals, runScript } from "../utils/cli.js";
import { ensureFunded } from "../utils/contract.js";
import { deployTestStrategies, parseQuantity, parseStrategy } from "../utils/deploy_tools.js";
import { config } from "../utils/env_config.js";

await runScript(async () => {
  const [, asset, quantity = "1", strategy = "blend"] = positionals;
  const { admin } = config();
  await ensureFunded(admin.publicKey());
  await deployTestStrategies(asset, parseStrategy(strategy), parseQuantity(quantity), admin);
});
