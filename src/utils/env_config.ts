import { Asset, Horizon, Keypair, rpc } from "@stellar/stellar-sdk";
import dotenv from "dotenv";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

/** Every path in the tooling hangs from here, whatever directory the script is run from. */
export const REPO_ROOT = fileURLToPath(new URL("../../", import.meta.url));
export const ENV_FILE = `${REPO_ROOT}.env`;

dotenv.config({ path: ENV_FILE, quiet: true });

/** Third-party contracts we build on. They are not ours, so they do not go in `public/`. */
export interface ExternalContracts {
  soroswap_router: string;
  blnd_token: string;
  usdc: string;
  blend_pool: string;
  cetes?: string;
  blend_pool_cetes?: string;
  /** Comet pool where `setup-testnet` turns BLND into USDC. Testnet only. */
  blnd_usdc_pool?: string;
}

interface NetworkConfig {
  network: string;
  friendbot_url?: string;
  horizon_rpc_url: string;
  soroban_rpc_url?: string;
  soroban_network_passphrase: string;
  blend_keeper: string;
  defindex_factory_admin: string;
  defindex_fee_receiver: string;
  defindex_fee: string;
  vault_fee: string;
  vault_fee_receiver: string;
  vault_manager: string;
  vault_emergency_manager: string;
  vault_rebalance_manager: string;
  vault_name: string;
  vault_symbol: string;
  external: ExternalContracts;
}

const REQUIRED = [
  "horizon_rpc_url",
  "soroban_network_passphrase",
  "blend_keeper",
  "defindex_factory_admin",
  "defindex_fee_receiver",
  "defindex_fee",
  "vault_fee",
  "vault_fee_receiver",
  "vault_manager",
  "vault_emergency_manager",
  "vault_rebalance_manager",
  "vault_name",
  "vault_symbol",
  "external",
] as const satisfies readonly (keyof NetworkConfig)[];

export class EnvConfig {
  readonly rpc: rpc.Server;
  readonly horizonRpc: Horizon.Server;
  readonly passphrase: string;
  readonly friendbot?: string;
  readonly external: ExternalContracts;

  private constructor(
    readonly network: string,
    readonly settings: NetworkConfig,
    rpcUrl: string
  ) {
    const allowHttp = network === "standalone";
    this.rpc = new rpc.Server(rpcUrl, { allowHttp });
    this.horizonRpc = new Horizon.Server(settings.horizon_rpc_url, { allowHttp });
    this.passphrase = settings.soroban_network_passphrase;
    this.friendbot = network === "mainnet" ? undefined : settings.friendbot_url;
    this.external = settings.external;
  }

  static load(network: string | undefined): EnvConfig {
    const { networkConfig } = JSON.parse(readFileSync(`${REPO_ROOT}configs.json`, "utf8")) as {
      networkConfig: NetworkConfig[];
    };
    const settings = networkConfig.find((entry) => entry.network === network);
    if (!network || !settings) {
      const known = networkConfig.map((entry) => entry.network).join(", ");
      throw new Error(`The first argument must be a network (${known}), got '${network ?? ""}'`);
    }
    const missing = REQUIRED.filter((field) => !settings[field]);
    if (missing.length > 0) throw new Error(`configs.json: '${network}' is missing ${missing.join(", ")}`);

    const rpcUrl = network === "mainnet" ? process.env.MAINNET_RPC_URL : settings.soroban_rpc_url;
    if (!rpcUrl) {
      throw new Error(network === "mainnet" ? "Set MAINNET_RPC_URL in .env" : `'${network}' has no soroban_rpc_url`);
    }
    return new EnvConfig(network, settings, rpcUrl);
  }

  /** The account that signs and pays for deployments. Read on use, so read-only scripts need no key. */
  get admin(): Keypair {
    return this.getUser("DEPLOYER_SECRET_KEY");
  }

  /** Contract address of XLM on this network. */
  get xlm(): string {
    return Asset.native().contractId(this.passphrase);
  }

  hasUser(name: string): boolean {
    return Boolean(process.env[name]);
  }

  /** Reads a secret key from .env. The error names the variable, never its value. */
  getUser(name: string): Keypair {
    const secret = process.env[name];
    if (!secret) throw new Error(`${name} is not set in .env`);
    try {
      return Keypair.fromSecret(secret);
    } catch {
      throw new Error(`${name} in .env is not a valid Stellar secret key`);
    }
  }
}

let loaded: EnvConfig | undefined;

/** Configuration of the network named by the first command line argument. */
export const config = (network = process.argv[2]): EnvConfig => {
  if (loaded?.network === network && loaded) return loaded;
  try {
    return (loaded = EnvConfig.load(network));
  } catch (error) {
    // Modules load their configuration on import, before a script can handle the error.
    console.error(`Error: ${(error as Error).message}`);
    process.exit(1);
  }
};
