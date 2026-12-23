/**
 * Tests of who controls a vault: the four roles, how they are handed over, and the upgrade.
 */
import { getContractWasmHash, readContract } from "../../utils/contract.js";
import { setEmergencyManager, setFeeReceiver, setManager, setRebalanceManager, upgradeVault } from "../../utils/vault.js";
import { blendAsset, Context, createTestVault } from "../context.js";
import { assert } from "../harness.js";

const UNAUTHORIZED = 130;

/** Roles and upgrades. */
export async function rolesAndUpgrade(context: Context) {
  const { suite, addressBook, admin, stranger, user } = context;
  const vault = await createTestVault(context, [blendAsset(addressBook, "xlm", 1)]);
  const manager = { signer: admin.publicKey() };
  const next = user.publicKey();
  const changes = [
    { role: "rebalance_manager", set: setRebalanceManager, rejection: manager },
    { role: "fee_receiver", set: setFeeReceiver, rejection: { code: [UNAUTHORIZED] } },
    { role: "emergency_manager", set: setEmergencyManager, rejection: manager },
  ];
  for (const { role, set, rejection } of changes) {
    await suite.rejects(`set_${role} by someone without a role`, rejection, () => set(vault, next, stranger));
    await suite.step(`set_${role}`, async () => {
      const result = await set(vault, next, admin);
      assert((await readContract(vault, `get_${role}`)) === next, `${role} did not change`);
      return result;
    });
  }

  await suite.rejects("set_manager by someone who is not the manager", manager, () => setManager(vault, next, stranger));
  await suite.step("set_manager", async () => {
    const result = await setManager(vault, next, admin);
    assert((await readContract(vault, "get_manager")) === next, "manager did not change");
    return result;
  });
  await suite.rejects("set_manager by the previous manager", { signer: next }, () =>
    setManager(vault, admin.publicKey(), admin)
  );

  // Upgrades to different code, the factory's, to check that the code changes.
  const other = addressBook.getWasmHash("defindex_factory");
  await suite.rejects("an upgrade by someone who is not the manager", { signer: next }, () =>
    upgradeVault(vault, other, stranger)
  );
  await suite.step("upgrade", async () => {
    const result = await upgradeVault(vault, other, user);
    assert((await getContractWasmHash(vault)) === other, "the vault is still running the old code");
    return result;
  });
}
