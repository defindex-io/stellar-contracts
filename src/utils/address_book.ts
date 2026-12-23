import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { DRY_RUN } from "./cli.js";
import { REPO_ROOT } from "./env_config.js";

/**
 * Contract addresses and WASM hashes of one network.
 *
 * `.soroban/` (gitignored) is what this checkout deployed; `public/` (checked in) is what we
 * publish for others to read. `publish-addresses` moves entries from the first to the second.
 */
export class AddressBook {
  private constructor(
    private readonly path: string,
    readonly ids: Record<string, string>,
    readonly hashes: Record<string, string>
  ) {}

  static loadFromFile(network: string, folder: ".soroban" | "public" = ".soroban"): AddressBook {
    const path = `${folder}/${network}.contracts.json`;
    let content = "{}";
    try {
      content = readFileSync(REPO_ROOT + path, "utf8");
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== "ENOENT") throw error;
    }
    const { ids = {}, hashes = {} } = JSON.parse(content);
    return new AddressBook(path, ids, hashes);
  }

  /** A dry run deployed nothing, so it has nothing to record. */
  writeToFile() {
    if (DRY_RUN) return;
    mkdirSync(`${REPO_ROOT}${this.path.split("/")[0]}`, { recursive: true });
    writeFileSync(REPO_ROOT + this.path, `${JSON.stringify({ ids: this.ids, hashes: this.hashes }, null, 2)}\n`);
  }

  getContractId(key: string): string {
    const id = this.ids[key];
    if (!id) throw new Error(`No address for '${key}' in ${this.path}. Deploy it first.`);
    return id;
  }

  setContractId(key: string, id: string) {
    this.ids[key] = id;
  }

  getWasmHash(key: string): string {
    const hash = this.hashes[key];
    if (!hash) throw new Error(`No WASM hash for '${key}' in ${this.path}. Install it first.`);
    return hash;
  }

  setWasmHash(key: string, hash: string) {
    this.hashes[key] = hash;
  }
}
