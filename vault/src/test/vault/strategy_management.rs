extern crate std;
use soroban_sdk::{
    symbol_short,
    testutils::{Address as _, Events, MockAuth, MockAuthInvoke},
    vec as svec, Address, Env, FromVal, IntoVal, Map, String, Symbol, Val, Vec,
};

use crate::constants::{MAX_STRATEGIES, STRATEGIES_REGISTRY};
use crate::events::{StrategyAddedEvent, StrategyRemovedEvent};
use crate::report::Report as StoredReport;
use crate::storage::get_report;
use crate::test::defindex_vault::{
    AssetInvestmentAllocation, AssetStrategySet, ContractError, CurrentAssetInvestmentAllocation,
    DeFindexVaultClient, Instruction, RolesDataKey, Strategy, 
};
use crate::test::mock_strategy::{MockStrategy, MockStrategyClient, Mode};
use crate::test::{create_defindex_vault, DeFindexVaultTest};

mod registry {
    soroban_sdk::contractimport!(
        file = "../target/wasm32v1-none/release/strategies_registry.optimized.wasm"
    );
}

const UNIT: i128 = 10_000_000;

struct Setup<'a> {
    test: DeFindexVaultTest<'a>,
    registry: registry::Client<'a>,
    vault: DeFindexVaultClient<'a>,
    /// The strategies the vault is created with, by asset
    strategies: std::vec::Vec<std::vec::Vec<MockStrategyClient<'a>>>,
    user: Address,
}

/// Creates a vault with `counts[i]` strategies for token `i` and a 20% fee.
fn setup<'a>(counts: &[usize]) -> Setup<'a> {
    let mut test = DeFindexVaultTest::setup();
    let env = test.env.clone();
    // The first generated address is the registry placeholder
    test.emergency_manager = Address::generate(&env);
    env.mock_all_auths();

    let registry_address = Address::from_str(&env, STRATEGIES_REGISTRY);
    env.register_at(
        &registry_address,
        registry::WASM,
        (Address::generate(&env),),
    );

    let tokens = [test.token_0.address.clone(), test.token_1.address.clone()];
    let mut assets = Vec::new(&env);
    let mut strategies = std::vec![];
    for (token, count) in tokens.iter().zip(counts) {
        let clients: std::vec::Vec<_> = (0..*count).map(|_| new_strategy(&env, token)).collect();
        let mut set = Vec::new(&env);
        for client in &clients {
            set.push_back(Strategy {
                address: client.address.clone(),
                name: name(&env),
                paused: false,
            });
        }
        assets.push_back(AssetStrategySet {
            address: token.clone(),
            strategies: set,
        });
        strategies.push(clients);
    }

    let mut roles: Map<u32, Address> = Map::new(&env);
    roles.set(RolesDataKey::Manager as u32, test.manager.clone());
    roles.set(
        RolesDataKey::EmergencyManager as u32,
        test.emergency_manager.clone(),
    );
    roles.set(
        RolesDataKey::VaultFeeReceiver as u32,
        test.vault_fee_receiver.clone(),
    );
    roles.set(
        RolesDataKey::RebalanceManager as u32,
        test.rebalance_manager.clone(),
    );
    let mut name_symbol: Map<String, String> = Map::new(&env);
    name_symbol.set(
        String::from_str(&env, "name"),
        String::from_str(&env, "dfToken"),
    );
    name_symbol.set(
        String::from_str(&env, "symbol"),
        String::from_str(&env, "DFT"),
    );
    let vault = create_defindex_vault(
        &env,
        assets,
        roles,
        2000u32,
        test.defindex_protocol_receiver.clone(),
        2500u32,
        test.soroswap_router.address.clone(),
        name_symbol,
        true,
    );

    let user = Address::generate(&env);
    test.token_0_admin_client.mint(&user, &(1_000_000 * UNIT));
    test.token_1_admin_client.mint(&user, &(1_000_000 * UNIT));

    let registry = registry::Client::new(&env, &registry_address);
    Setup {
        test,
        registry,
        vault,
        strategies,
        user,
    }
}

fn name(env: &Env) -> String {
    String::from_str(env, "Mock")
}

fn new_strategy<'a>(env: &Env, asset: &Address) -> MockStrategyClient<'a> {
    MockStrategyClient::new(env, &env.register(MockStrategy, (asset,)))
}

impl<'a> Setup<'a> {
    fn env(&self) -> &Env {
        &self.test.env
    }

    /// Creates a strategy for token 0 and lists it.
    fn listed_strategy(&self) -> MockStrategyClient<'a> {
        let strategy = new_strategy(self.env(), &self.test.token_0.address);
        self.registry.register(&strategy.address);
        strategy
    }

    fn deposit(&self, amounts: &[i128], invest: bool) -> DepositResult {
        let amounts = Vec::from_slice(self.env(), amounts);
        self.vault.deposit(&amounts, &amounts, &self.user, &invest)
    }

    fn withdraw(&self, shares: i128) -> Vec<i128> {
        let min = Vec::from_slice(self.env(), &std::vec![0; self.strategies.len()]);
        self.vault.withdraw(&shares, &min, &self.user)
    }

    fn invest(&self, strategy: &MockStrategyClient, amount: i128) {
        let instruction = Instruction::Invest(strategy.address.clone(), amount);
        self.vault
            .rebalance(&self.test.manager, &svec![self.env(), instruction]);
    }

    fn gain(&self, strategy: &MockStrategyClient, amount: i128) {
        self.test
            .token_0_admin_client
            .mint(&strategy.address, &amount);
    }

    /// Updates the reports and locks the fees on the gains so far.
    fn refresh(&self) {
        self.vault.get_asset_amounts_per_shares(&1);
    }

    /// The stored report. Unlike `report()`, this does not update it.
    fn stored_report(&self, strategy: &Address) -> StoredReport {
        self.env()
            .as_contract(&self.vault.address, || get_report(self.env(), strategy))
    }

    fn balance(&self, strategy: &MockStrategyClient) -> i128 {
        strategy.balance(&self.vault.address)
    }

    fn idle(&self) -> i128 {
        self.test.token_0.balance(&self.vault.address)
    }

    /// Everything a reverted call has to leave as it was.
    fn state(&self) -> State {
        (
            self.vault.fetch_total_managed_funds(),
            self.strategies[0]
                .iter()
                .map(|s| self.stored_report(&s.address))
                .collect(),
            self.vault.get_assets(),
            self.vault.total_supply(),
            self.test.token_0.balance(&self.user),
        )
    }

    fn last_event(&self) -> (Vec<Val>, Val) {
        let (contract, topics, data) = self.env().events().all().last().unwrap();
        assert_eq!(contract, self.vault.address);
        (topics, data)
    }

    fn topics(&self, name: Symbol) -> Vec<Val> {
        ("DeFindexVault", name).into_val(self.env())
    }

    fn as_caller(&self, caller: &Address, fn_name: &'static str, args: Vec<Val>) {
        self.env().mock_auths(&[MockAuth {
            address: caller,
            invoke: &MockAuthInvoke {
                contract: &self.vault.address,
                fn_name,
                args,
                sub_invokes: &[],
            },
        }]);
    }
}

type DepositResult = (
    Vec<i128>,
    i128,
    Option<Vec<Option<AssetInvestmentAllocation>>>,
);
type State = (
    Vec<CurrentAssetInvestmentAllocation>,
    std::vec::Vec<StoredReport>,
    Vec<AssetStrategySet>,
    i128,
    i128,
);

#[test]
fn add_strategy_puts_it_first_in_its_asset() {
    let s = setup(&[1, 1]);
    let strategy = s.listed_strategy();

    s.vault.add_strategy(&strategy.address, &name(s.env()));

    let (topics, data) = s.last_event();
    assert_eq!(topics, s.topics(symbol_short!("added")));
    assert_eq!(
        StrategyAddedEvent::from_val(s.env(), &data),
        StrategyAddedEvent {
            strategy_address: strategy.address.clone(),
            asset: s.test.token_0.address.clone(),
            name: name(s.env()),
        }
    );
    let assets = s.vault.get_assets();
    assert_eq!(assets.get(0).unwrap().strategies.len(), 2);
    assert_eq!(
        assets.get(0).unwrap().strategies.get(0).unwrap(),
        Strategy {
            address: strategy.address.clone(),
            name: name(s.env()),
            paused: false
        }
    );
    assert_eq!(assets.get(1).unwrap().strategies.len(), 1);

    s.deposit(&[100 * UNIT, 100 * UNIT], false);
    s.invest(&strategy, 40 * UNIT);
    assert_eq!(s.balance(&strategy), 40 * UNIT);
}

#[test]
fn add_strategy_needs_a_listed_strategy() {
    let s = setup(&[1]);
    let strategy = new_strategy(s.env(), &s.test.token_0.address);
    let add = || s.vault.try_add_strategy(&strategy.address, &name(s.env()));

    assert_eq!(add(), Err(Ok(ContractError::StrategyNotListed)));
    s.registry.register(&strategy.address);
    s.registry.unregister(&strategy.address);
    assert_eq!(add(), Err(Ok(ContractError::StrategyNotListed)));
    s.registry.register(&strategy.address);
    assert_eq!(add(), Ok(Ok(())));
}

#[test]
fn unregistered_strategy_stays_in_the_vault() {
    let s = setup(&[1]);
    let strategy = s.listed_strategy();
    s.vault.add_strategy(&strategy.address, &name(s.env()));
    s.registry.unregister(&strategy.address);

    s.deposit(&[100 * UNIT], false);
    s.invest(&strategy, 100 * UNIT);
    assert_eq!(s.balance(&strategy), 100 * UNIT);
    s.withdraw(100 * UNIT - 1000);
    assert_eq!(s.balance(&strategy), 1000);
}

#[test]
fn add_strategy_needs_an_asset_of_the_vault() {
    let s = setup(&[1]);
    let strategy = new_strategy(s.env(), &s.test.token_1.address);
    s.registry.register(&strategy.address);
    assert_eq!(
        s.vault.try_add_strategy(&strategy.address, &name(s.env())),
        Err(Ok(ContractError::StrategyDoesNotSupportAsset))
    );
}

#[test]
fn add_strategy_needs_a_new_strategy() {
    let s = setup(&[1]);
    let current = &s.strategies[0][0];
    s.registry.register(&current.address);
    assert_eq!(
        s.vault.try_add_strategy(&current.address, &name(s.env())),
        Err(Ok(ContractError::DuplicatedStrategy))
    );
}

#[test]
fn add_strategy_stops_at_the_maximum() {
    let s = setup(&[1]);
    for _ in 1..MAX_STRATEGIES {
        s.vault
            .add_strategy(&s.listed_strategy().address, &name(s.env()));
    }
    let strategy = s.listed_strategy();
    let add = || s.vault.try_add_strategy(&strategy.address, &name(s.env()));
    assert_eq!(add(), Err(Ok(ContractError::WrongStrategiesLength)));

    s.vault.remove_strategy(&s.strategies[0][0].address);
    assert_eq!(add(), Ok(Ok(())));
}

#[test]
fn add_strategy_needs_a_zero_balance() {
    let s = setup(&[1]);
    let strategy = s.listed_strategy();
    let add = || s.vault.try_add_strategy(&strategy.address, &name(s.env()));

    strategy.set_mode(&Mode::NoBalance);
    assert!(add().is_err());

    strategy.set_mode(&Mode::Normal);
    s.test.token_0_admin_client.mint(&s.vault.address, &UNIT);
    strategy.deposit(&UNIT, &s.vault.address);
    assert_eq!(add(), Err(Ok(ContractError::StrategyNotEmpty)));

    strategy.withdraw(&UNIT, &s.vault.address, &s.user);
    assert_eq!(add(), Ok(Ok(())));
}

#[test]
fn a_new_strategy_takes_no_part_until_it_is_funded() {
    let s = setup(&[2]);
    let [first, second] = &s.strategies[0][..] else {
        unreachable!()
    };
    s.deposit(&[100 * UNIT], false);
    s.invest(first, 33 * UNIT + 1);
    s.invest(second, 67 * UNIT - 1);
    let new = s.listed_strategy();
    s.vault.add_strategy(&new.address, &name(s.env()));

    // The amounts do not split evenly between the funded strategies
    assert_eq!(s.withdraw(10 * UNIT + 1).get(0), Some(10 * UNIT + 1));
    s.deposit(&[7 * UNIT + 1], true);
    assert_eq!(s.idle(), 0);
    assert_eq!(s.balance(&new), 0);
    assert_eq!(s.balance(first) + s.balance(second), 97 * UNIT);

    // Once funded, it takes its part
    s.test.token_0_admin_client.mint(&s.vault.address, &(97 * UNIT));
    s.invest(&new, 97 * UNIT);
    s.deposit(&[10 * UNIT], true);
    assert_eq!(s.balance(&new), 102 * UNIT);
}

#[test]
fn remove_strategy_deletes_its_report() {
    let s = setup(&[2]);
    let [kept, removed] = &s.strategies[0][..] else {
        unreachable!()
    };
    s.deposit(&[100 * UNIT], false);
    s.invest(removed, 100 * UNIT);
    s.gain(removed, 10 * UNIT);
    s.refresh();
    let remove = || s.vault.try_remove_strategy(&removed.address);

    assert_eq!(remove(), Err(Ok(ContractError::StrategyNotEmpty)));
    removed.set_mode(&Mode::NoBalance);
    assert!(remove().is_err());
    removed.set_mode(&Mode::Normal);
    let instruction = Instruction::Unwind(removed.address.clone(), 108 * UNIT);
    s.vault
        .rebalance(&s.test.manager, &svec![s.env(), instruction]);
    assert_eq!(remove(), Ok(Ok(())));

    let (topics, data) = s.last_event();
    assert_eq!(topics, s.topics(symbol_short!("removed")));
    assert_eq!(
        StrategyRemovedEvent::from_val(s.env(), &data),
        StrategyRemovedEvent {
            strategy_address: removed.address.clone(),
            asset: s.test.token_0.address.clone(),
            name: name(s.env()),
        }
    );
    let strategies = s.vault.get_assets().get(0).unwrap().strategies;
    assert_eq!(strategies.len(), 1);
    assert_eq!(strategies.get(0).unwrap().address, kept.address);
    assert_eq!(remove(), Err(Ok(ContractError::StrategyNotFound)));

    // Added again, it starts with an empty report
    s.registry.register(&removed.address);
    s.vault.add_strategy(&removed.address, &name(s.env()));
    let empty = StoredReport {
        prev_balance: 0,
        gains_or_losses: 0,
        locked_fee: 0,
    };
    assert_eq!(s.stored_report(&removed.address), empty);
}

#[test]
fn remove_strategy_needs_an_empty_report() {
    let s = setup(&[2]);
    let strategy = &s.strategies[0][0];
    s.deposit(&[100 * UNIT], false);
    s.invest(strategy, 40 * UNIT);
    let remove = || s.vault.try_remove_strategy(&strategy.address);

    // It reads 0 with funds inside, before and after a rescue
    strategy.set_mode(&Mode::ZeroBalance);
    assert_eq!(remove(), Err(Ok(ContractError::StrategyNotEmpty)));
    s.vault.rescue(&strategy.address, &s.test.manager);
    assert_eq!(remove(), Err(Ok(ContractError::StrategyNotEmpty)));

    strategy.set_mode(&Mode::Normal);
    assert_eq!(
        s.vault
            .fetch_total_managed_funds()
            .get(0)
            .unwrap()
            .total_amount,
        100 * UNIT
    );
    s.vault.rescue(&strategy.address, &s.test.manager);
    assert_eq!(s.idle(), 100 * UNIT);
    assert_eq!(remove(), Ok(Ok(())));
}

#[test]
fn a_vault_can_have_no_strategies() {
    let s = setup(&[1]);
    s.vault.remove_strategy(&s.strategies[0][0].address);
    s.deposit(&[100 * UNIT], true);
    assert_eq!(s.idle(), 100 * UNIT);
    assert_eq!(s.withdraw(40 * UNIT).get(0), Some(40 * UNIT));
    s.vault
        .add_strategy(&s.listed_strategy().address, &name(s.env()));
}

#[test]
fn only_the_manager_adds_and_removes_strategies() {
    let s = setup(&[1]);
    let added = s.listed_strategy().address;
    let removed = s.strategies[0][0].address.clone();
    let add_args: Vec<Val> = (added.clone(), name(s.env())).into_val(s.env());
    let remove_args: Vec<Val> = (removed.clone(),).into_val(s.env());

    let others = [
        &s.test.emergency_manager,
        &s.test.rebalance_manager,
        &s.user,
    ];
    for caller in others {
        s.as_caller(caller, "add_strategy", add_args.clone());
        assert!(s.vault.try_add_strategy(&added, &name(s.env())).is_err());
        s.as_caller(caller, "remove_strategy", remove_args.clone());
        assert!(s.vault.try_remove_strategy(&removed).is_err());
    }
    s.as_caller(&s.test.manager, "add_strategy", add_args);
    s.vault.add_strategy(&added, &name(s.env()));
    s.as_caller(&s.test.manager, "remove_strategy", remove_args);
    s.vault.remove_strategy(&removed);
}

#[test]
fn nothing_changes_while_a_balance_cannot_be_read() {
    let s = setup(&[2]);
    let first = &s.strategies[0][0];
    s.deposit(&[100 * UNIT], false);
    s.invest(first, 30 * UNIT);
    let state = s.state();

    first.set_mode(&Mode::NoBalance);
    let amounts = svec![s.env(), 10 * UNIT];
    let min = svec![s.env(), 0];
    for invest in [true, false] {
        assert!(s
            .vault
            .try_deposit(&amounts, &amounts, &s.user, &invest)
            .is_err());
    }
    assert!(s.vault.try_withdraw(&UNIT, &min, &s.user).is_err());
    assert!(s.vault.try_rescue(&first.address, &s.test.manager).is_err());
    assert!(s.vault.try_remove_strategy(&first.address).is_err());

    first.set_mode(&Mode::Normal);
    assert_eq!(s.state(), state);
    s.deposit(&[10 * UNIT], true);
    s.withdraw(UNIT);
    s.vault.rescue(&first.address, &s.test.manager);
    s.vault.remove_strategy(&first.address);
    assert_eq!(
        s.vault
            .fetch_total_managed_funds()
            .get(0)
            .unwrap()
            .total_amount,
        109 * UNIT
    );
}

#[test]
fn rescue_and_remove_only_read_their_strategy() {
    let s = setup(&[2]);
    let [first, second] = &s.strategies[0][..] else {
        unreachable!()
    };
    s.deposit(&[100 * UNIT], false);
    s.invest(first, 30 * UNIT);
    second.set_mode(&Mode::NoBalance);
    s.vault.rescue(&first.address, &s.test.manager);
    s.vault.remove_strategy(&first.address);
    assert_eq!(s.idle(), 100 * UNIT);
}
