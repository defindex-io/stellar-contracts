use soroban_sdk::{testutils::Address as _, vec as svec, Address, Bytes, Map, String, Vec};

use crate::{
    blend_strategy::{create_blend_strategy_contract, BlendStrategyClient},
    hodl_strategy::create_hodl_strategy_contract,
    setup::{blend_setup::Request, create_vault_one_blend_strategy, VaultOneBlendStrategy},
    test::{EnvTestUtils, IntegrationTest, DAY_IN_LEDGERS},
    vault::defindex_vault_contract::{
        self, AssetStrategySet, Instruction, RolesDataKey, Strategy, VaultContractClient,
    },
};

// The registry address the vault is built with
#[path = "../../../vault/src/constants.rs"]
#[allow(dead_code)]
mod constants;

mod registry {
    soroban_sdk::contractimport!(
        file = "../target/wasm32v1-none/release/strategies_registry.optimized.wasm"
    );
}

/// The vault deployed on mainnet, `defindex_vault` in `public/mainnet.contracts.json`.
mod deployed_vault {
    soroban_sdk::contractimport!(file = "wasms/defindex_vault_ae3409a4.wasm");
}

const UNIT: i128 = 1_0_000_000;

struct Setup<'a> {
    blend: VaultOneBlendStrategy<'a>,
    registry: registry::Client<'a>,
    router: Address,
}

impl<'a> Setup<'a> {
    /// A Blend pool that earns interest and a registry.
    fn new() -> Self {
        let blend = create_vault_one_blend_strategy();
        let env = &blend.setup.env;
        let request = |request_type, amount| Request {
            address: blend.usdc.address.clone(),
            amount,
            request_type,
        };
        let requests = svec![env, request(2, 200_000 * UNIT), request(4, 150_000 * UNIT)];
        let admin = &blend.admin;
        blend
            .blend_pool_client
            .submit(admin, admin, admin, &requests);

        let registry_address = Address::from_str(env, constants::STRATEGIES_REGISTRY);
        env.register_at(&registry_address, registry::WASM, (Address::generate(env),));
        let registry = registry::Client::new(env, &registry_address);
        registry.strategies(); // extends its lifetime past the time jumps
        let router = Address::generate(env);
        Setup {
            blend,
            registry,
            router,
        }
    }

    fn blend_strategy(&self) -> Address {
        create_blend_strategy_contract(
            &self.blend.setup.env,
            &self.blend.usdc.address,
            &self.blend.blend_pool_client.address,
            &self.blend.blnd.address,
            &self.router,
            40 * UNIT,
            &self.blend.keeper,
        )
    }

    fn vault(&self, wasm: &[u8], strategies: &[Address]) -> VaultContractClient<'a> {
        let env = &self.blend.setup.env;
        let mut set = Vec::new(env);
        for address in strategies {
            let name = String::from_str(env, "Strategy");
            set.push_back(Strategy {
                address: address.clone(),
                name,
                paused: false,
            });
        }
        let asset = AssetStrategySet {
            address: self.blend.usdc.address.clone(),
            strategies: set,
        };
        let mut roles: Map<u32, Address> = Map::new(env);
        roles.set(RolesDataKey::Manager as u32, self.blend.manager.clone());
        roles.set(
            RolesDataKey::EmergencyManager as u32,
            self.blend.emergency_manager.clone(),
        );
        roles.set(
            RolesDataKey::VaultFeeReceiver as u32,
            self.blend.fee_receiver.clone(),
        );
        roles.set(
            RolesDataKey::RebalanceManager as u32,
            Address::generate(env),
        );
        let mut name_symbol: Map<String, String> = Map::new(env);
        name_symbol.set(
            String::from_str(env, "name"),
            String::from_str(env, "Vault"),
        );
        name_symbol.set(
            String::from_str(env, "symbol"),
            String::from_str(env, "VLT"),
        );
        let args = (
            svec![env, asset],
            roles,
            2000u32,
            self.blend.setup.defindex_receiver.clone(),
            2500u32,
            self.router.clone(),
            name_symbol,
            true,
        );
        VaultContractClient::new(env, &env.register(wasm, args))
    }

    fn user(&self, amount: i128) -> Address {
        let user = Address::generate(&self.blend.setup.env);
        self.blend.usdc_client.mint(&user, &amount);
        user
    }

    fn deposit(
        &self,
        vault: &VaultContractClient,
        user: &Address,
        amount: i128,
        invest: bool,
    ) -> i128 {
        let amounts = svec![&self.blend.setup.env, amount];
        vault.deposit(&amounts, &amounts, user, &invest).1
    }

    fn withdraw(&self, vault: &VaultContractClient, user: &Address, shares: i128) -> i128 {
        vault
            .withdraw(&shares, &svec![&self.blend.setup.env, 0], user)
            .get(0)
            .unwrap()
    }

    fn invest(&self, vault: &VaultContractClient, strategy: &Address, amount: i128) {
        let instruction = Instruction::Invest(strategy.clone(), amount);
        vault.rebalance(
            &self.blend.manager,
            &svec![&self.blend.setup.env, instruction],
        );
    }

    fn balance(&self, vault: &VaultContractClient, strategy: &Address) -> i128 {
        BlendStrategyClient::new(&self.blend.setup.env, strategy).balance(&vault.address)
    }

    /// Adds a new listed Blend strategy to the vault.
    fn add_blend_strategy(&self, vault: &VaultContractClient) -> Address {
        let strategy = self.blend_strategy();
        self.registry.register(&strategy);
        vault.add_strategy(&strategy, &String::from_str(&self.blend.setup.env, "New"));
        strategy
    }
}

fn total(vault: &VaultContractClient) -> i128 {
    vault
        .fetch_total_managed_funds()
        .get(0)
        .unwrap()
        .total_amount
}

#[test]
fn upgraded_vault_keeps_its_state_and_swaps_its_strategies() {
    let s = Setup::new();
    let env = &s.blend.setup.env;
    let hodl = create_hodl_strategy_contract(env, &s.blend.usdc.address).address;
    let old = [s.blend_strategy(), s.blend_strategy(), hodl];
    let vault = s.vault(deployed_vault::WASM, &old);
    let users = [s.user(1_000 * UNIT), s.user(1_000 * UNIT)];

    // Funds in every strategy, idle funds, locked fees and a paused strategy
    s.deposit(&vault, &users[0], 700 * UNIT, false);
    s.deposit(&vault, &users[1], 300 * UNIT, false);
    s.invest(&vault, &old[0], 500 * UNIT);
    s.invest(&vault, &old[1], 200 * UNIT);
    s.invest(&vault, &old[2], 100 * UNIT);
    env.jump(DAY_IN_LEDGERS * 14);
    vault.report();
    vault.lock_fees(&None);
    vault.pause_strategy(&old[1], &s.blend.manager);

    let state = || {
        (
            (
                vault.get_assets(),
                vault.fetch_total_managed_funds(),
                vault.report(),
            ),
            (
                vault.total_supply(),
                vault.balance(&users[0]),
                vault.balance(&users[1]),
            ),
            (vault.get_asset_amounts_per_shares(&UNIT), vault.get_fees()),
            (
                vault.get_manager(),
                vault.get_emergency_manager(),
                vault.get_rebalance_manager(),
            ),
            (
                vault.get_fee_receiver(),
                vault.name(),
                vault.symbol(),
                vault.decimals(),
            ),
        )
    };
    let before = state();
    assert!(vault.report().get(0).unwrap().locked_fee > 0);
    assert!(vault.report().get(1).unwrap().locked_fee > 0);

    let wasm = env
        .deployer()
        .upload_contract_wasm(defindex_vault_contract::WASM);
    vault.upgrade(&wasm);

    assert_eq!(state(), before);

    // Deposits and withdrawals work as before
    let before = total(&vault);
    let price = total(&vault) * UNIT / vault.total_supply();
    let shares = s.deposit(&vault, &users[0], 100 * UNIT, true);
    assert!((total(&vault) - before - 100 * UNIT).abs() <= 5);
    assert!((shares * price / UNIT - 100 * UNIT).abs() <= 1_000);
    s.withdraw(&vault, &users[1], 100 * UNIT);
    s.invest(&vault, &old[0], 10 * UNIT);

    // A withdrawal that needs the strategies is paid while the new one is empty
    let new = s.add_blend_strategy(&vault);
    assert!(s.blend.usdc.balance(&vault.address) < 300 * UNIT);
    let paid = s.withdraw(&vault, &users[0], 300 * UNIT);
    assert_eq!(s.blend.usdc.balance(&users[0]), 200 * UNIT + paid);
    assert_eq!(s.balance(&vault, &new), 0);

    // Everything moves to the new strategy
    let before = total(&vault);
    for strategy in &old {
        vault.rescue(strategy, &s.blend.emergency_manager);
        assert_eq!(s.balance(&vault, strategy), 0);
        vault.remove_strategy(strategy);
    }
    let idle = s.blend.usdc.balance(&vault.address);
    assert_eq!(total(&vault), idle);
    s.invest(&vault, &new, idle);
    // The new strategy keeps 1000 of its first deposit
    assert!((before - total(&vault)).abs() <= 1_010);
    assert_eq!(vault.get_assets().get(0).unwrap().strategies.len(), 1);

    let invested = s.balance(&vault, &new);
    s.deposit(&vault, &users[1], 50 * UNIT, true);
    assert!((s.balance(&vault, &new) - invested - 50 * UNIT).abs() <= 1);
    env.jump(DAY_IN_LEDGERS * 7);
    for user in &users {
        assert!(s.withdraw(&vault, user, vault.balance(user)) > 0);
    }
    assert_eq!(vault.total_supply(), 1000);
}
