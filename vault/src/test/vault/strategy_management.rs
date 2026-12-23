extern crate std;
use soroban_sdk::{
    symbol_short,
    testutils::{Address as _, Events, MockAuth, MockAuthInvoke},
    vec as svec, Address, Env, FromVal, IntoVal, Map, String, Symbol, Val, Vec,
};

use crate::constants::{MAX_STRATEGIES, STRATEGIES_REGISTRY};
use crate::events::{LiquidityStrategyChangedEvent, StrategyAddedEvent, StrategyRemovedEvent};
use crate::report::Report as StoredReport;
use crate::storage::get_report;
use crate::test::defindex_vault::{
    AssetInvestmentAllocation, AssetStrategySet, ContractError, CurrentAssetInvestmentAllocation,
    DeFindexVaultClient, Instruction, RolesDataKey, Strategy, StrategyAllocation,
};
use crate::test::mock_strategy::{MockStrategy, MockStrategyClient, Mode};
use crate::test::{create_defindex_vault, DeFindexVaultTest};

mod registry {
    soroban_sdk::contractimport!(
        file = "../target/wasm32v1-none/release/strategies_registry.optimized.wasm"
    );
}

pub(super) const UNIT: i128 = 10_000_000;

pub(super) struct Setup<'a> {
    pub test: DeFindexVaultTest<'a>,
    pub registry: registry::Client<'a>,
    pub vault: DeFindexVaultClient<'a>,
    /// The strategies the vault is created with, by asset
    pub strategies: std::vec::Vec<std::vec::Vec<MockStrategyClient<'a>>>,
    pub user: Address,
}

/// Creates a vault with `counts[i]` strategies for token `i` and a 20% fee.
pub(super) fn setup<'a>(counts: &[usize]) -> Setup<'a> {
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

pub(super) fn name(env: &Env) -> String {
    String::from_str(env, "Mock")
}

pub(super) fn new_strategy<'a>(env: &Env, asset: &Address) -> MockStrategyClient<'a> {
    MockStrategyClient::new(env, &env.register(MockStrategy, (asset,)))
}

impl<'a> Setup<'a> {
    pub fn env(&self) -> &Env {
        &self.test.env
    }

    /// Creates a strategy for token 0 and lists it.
    pub fn listed_strategy(&self) -> MockStrategyClient<'a> {
        let strategy = new_strategy(self.env(), &self.test.token_0.address);
        self.registry.register(&strategy.address);
        strategy
    }

    pub fn deposit(&self, amounts: &[i128], invest: bool) -> DepositResult {
        let amounts = Vec::from_slice(self.env(), amounts);
        self.vault.deposit(&amounts, &amounts, &self.user, &invest)
    }

    pub fn withdraw(&self, shares: i128) -> Vec<i128> {
        let min = Vec::from_slice(self.env(), &std::vec![0; self.strategies.len()]);
        self.vault.withdraw(&shares, &min, &self.user)
    }

    pub fn invest(&self, strategy: &MockStrategyClient, amount: i128) {
        let instruction = Instruction::Invest(strategy.address.clone(), amount);
        self.vault
            .rebalance(&self.test.manager, &svec![self.env(), instruction]);
    }

    pub fn set_liquidity(&self, strategy: Option<&MockStrategyClient>) {
        self.vault.set_liquidity_strategy(
            &self.test.manager,
            &self.test.token_0.address,
            &strategy.map(|s| s.address.clone()),
        );
    }

    fn liquidity(&self) -> Option<Address> {
        self.vault
            .get_liquidity_strategy(&self.test.token_0.address)
    }

    pub fn gain(&self, strategy: &MockStrategyClient, amount: i128) {
        self.test
            .token_0_admin_client
            .mint(&strategy.address, &amount);
    }

    pub fn lose(&self, strategy: &MockStrategyClient, amount: i128) {
        self.test.token_0.burn(&strategy.address, &amount);
    }

    /// Updates the reports and locks the fees on the gains so far.
    pub fn refresh(&self) {
        self.vault.get_asset_amounts_per_shares(&1);
    }

    /// The stored report. Unlike `report()`, this does not update it.
    pub fn stored_report(&self, strategy: &Address) -> StoredReport {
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
            self.liquidity(),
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

type Prepare = fn(&Setup);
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
    Option<Address>,
    i128,
);

#[test]
fn add_strategy_appends_it_to_its_asset() {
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
        assets.get(0).unwrap().strategies.get(1).unwrap(),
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

    s.set_liquidity(Some(&strategy));
    s.deposit(&[100 * UNIT], true);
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
fn remove_strategy_deletes_its_report_and_liquidity_role() {
    let s = setup(&[2]);
    let [kept, removed] = &s.strategies[0][..] else {
        unreachable!()
    };
    s.set_liquidity(Some(removed));
    s.deposit(&[100 * UNIT], true);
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
    assert_eq!(s.liquidity(), None);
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
    assert_eq!(s.liquidity(), None);
}

#[test]
fn removing_another_strategy_keeps_the_liquidity_strategy() {
    let s = setup(&[3]);
    s.set_liquidity(Some(&s.strategies[0][2]));
    s.vault.remove_strategy(&s.strategies[0][0].address);
    assert_eq!(s.liquidity(), Some(s.strategies[0][2].address.clone()));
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
fn manager_and_rebalance_manager_set_the_liquidity_strategy() {
    let s = setup(&[1]);
    let asset = s.test.token_0.address.clone();
    let strategy = Some(s.strategies[0][0].address.clone());
    let set = |caller: &Address, strategy: &Option<Address>| {
        let args = (caller.clone(), asset.clone(), strategy.clone()).into_val(s.env());
        s.as_caller(caller, "set_liquidity_strategy", args);
        s.vault.try_set_liquidity_strategy(caller, &asset, strategy)
    };

    for caller in [&s.test.emergency_manager, &s.user] {
        assert_eq!(set(caller, &strategy), Err(Ok(ContractError::Unauthorized)));
    }
    assert_eq!(s.liquidity(), None);
    for caller in [&s.test.manager, &s.test.rebalance_manager] {
        assert_eq!(set(caller, &strategy), Ok(Ok(())));
        assert_eq!(s.liquidity(), strategy);
        assert_eq!(set(caller, &None), Ok(Ok(())));
        assert_eq!(s.liquidity(), None);
    }

    // The caller has to sign
    s.env().mock_auths(&[]);
    assert!(s
        .vault
        .try_set_liquidity_strategy(&s.test.manager, &asset, &strategy)
        .is_err());
}

#[test]
fn set_liquidity_strategy_emits_an_event() {
    let s = setup(&[1]);
    for strategy in [Some(&s.strategies[0][0]), None] {
        s.set_liquidity(strategy);
        let (topics, data) = s.last_event();
        assert_eq!(topics, s.topics(symbol_short!("liquidity")));
        assert_eq!(
            LiquidityStrategyChangedEvent::from_val(s.env(), &data),
            LiquidityStrategyChangedEvent {
                asset: s.test.token_0.address.clone(),
                strategy_address: strategy.map(|s| s.address.clone()),
                name: strategy.map(|_| name(s.env())),
                caller: s.test.manager.clone(),
            }
        );
    }
}

#[test]
fn liquidity_strategy_has_to_be_in_the_asset() {
    let s = setup(&[1, 1]);
    let set = |asset: &Address, strategy: &MockStrategyClient| {
        let strategy = Some(strategy.address.clone());
        s.vault
            .try_set_liquidity_strategy(&s.test.manager, asset, &strategy)
    };
    let (asset_0, asset_1) = (&s.test.token_0.address, &s.test.token_1.address);

    let not_found = Err(Ok(ContractError::StrategyNotFound));
    assert_eq!(set(asset_0, &s.listed_strategy()), not_found);
    assert_eq!(set(asset_0, &s.strategies[1][0]), not_found);
    assert_eq!(
        set(&s.test.token_2.address, &s.strategies[0][0]),
        Err(Ok(ContractError::AssetNotFound))
    );
    assert_eq!(set(asset_1, &s.strategies[1][0]), Ok(Ok(())));
    assert_eq!(s.liquidity(), None);
}

/// Expected investments of a deposit in token 0, given the amount each strategy took.
fn investments(
    s: &Setup,
    amounts: &[Option<i128>],
) -> Option<Vec<Option<AssetInvestmentAllocation>>> {
    let paused = |i: usize| {
        s.vault
            .get_assets()
            .get(0)
            .unwrap()
            .strategies
            .get(i as u32)
            .unwrap()
            .paused
    };
    let mut strategy_allocations = Vec::new(s.env());
    for (i, amount) in amounts.iter().enumerate() {
        strategy_allocations.push_back(amount.map(|amount| StrategyAllocation {
            strategy_address: s.strategies[0][i].address.clone(),
            amount,
            paused: paused(i),
        }));
    }
    let allocation = AssetInvestmentAllocation {
        asset: s.test.token_0.address.clone(),
        strategy_allocations,
    };
    Some(svec![s.env(), Some(allocation)])
}

#[test]
fn deposit_goes_to_the_liquidity_strategy() {
    let s = setup(&[3]);
    s.deposit(&[90 * UNIT], false);
    for strategy in &s.strategies[0] {
        s.invest(strategy, 30 * UNIT);
    }
    s.set_liquidity(Some(&s.strategies[0][1]));

    let result = s.deposit(&[50 * UNIT], true);

    let expected = investments(&s, &[None, Some(50 * UNIT), None]);
    assert_eq!(result, (svec![s.env(), 50 * UNIT], 50 * UNIT, expected));
    assert_eq!(s.balance(&s.strategies[0][0]), 30 * UNIT);
    assert_eq!(s.balance(&s.strategies[0][1]), 80 * UNIT);
    assert_eq!(s.balance(&s.strategies[0][2]), 30 * UNIT);
    assert_eq!(s.idle(), 0);
    assert_eq!(
        s.stored_report(&s.strategies[0][1].address).prev_balance,
        80 * UNIT
    );
}

#[test]
fn deposit_stays_idle_when_it_cannot_be_invested() {
    let cases: [(&str, Prepare); 4] = [
        ("no liquidity strategy", |s| s.set_liquidity(None)),
        ("paused", |s| {
            s.vault
                .pause_strategy(&s.strategies[0][0].address, &s.test.manager)
        }),
        ("refuses the vault", |s| {
            s.strategies[0][0].set_mode(&Mode::RefuseDeposit)
        }),
        ("fails after the transfer", |s| {
            s.strategies[0][0].set_mode(&Mode::FailDeposit)
        }),
    ];
    for (case, prepare) in cases {
        let s = setup(&[2]);
        let strategy = &s.strategies[0][0];
        s.set_liquidity(Some(strategy));
        s.deposit(&[100 * UNIT], true);
        s.gain(strategy, 25 * UNIT);
        s.refresh();
        prepare(&s);
        let report = s.stored_report(&strategy.address);
        let price = s.vault.get_asset_amounts_per_shares(&(10 * UNIT));

        // 100 shares are worth 120, net of fees
        let result = s.deposit(&[60 * UNIT], true);

        let expected = investments(&s, &[None, None]);
        assert_eq!(
            result,
            (svec![s.env(), 60 * UNIT], 50 * UNIT, expected),
            "{case}"
        );
        assert_eq!(s.idle(), 60 * UNIT, "{case}");
        assert_eq!(s.balance(strategy), 125 * UNIT, "{case}");
        assert_eq!(s.stored_report(&strategy.address), report, "{case}");
        assert_eq!(
            s.vault.get_asset_amounts_per_shares(&(10 * UNIT)),
            price,
            "{case}"
        );
        assert_eq!(s.vault.balance(&s.user), 150 * UNIT - 1000, "{case}");
        assert_eq!(s.withdraw(50 * UNIT).get(0), Some(60 * UNIT), "{case}");
    }
}

#[test]
fn first_deposit_stays_idle_when_it_cannot_be_invested() {
    let s = setup(&[1]);
    s.set_liquidity(Some(&s.strategies[0][0]));
    s.strategies[0][0].set_mode(&Mode::RefuseDeposit);
    let result = s.deposit(&[UNIT], true);
    assert_eq!(
        result,
        (svec![s.env(), UNIT], UNIT, investments(&s, &[None]))
    );
    assert_eq!(s.idle(), UNIT);
}

#[test]
fn deposit_reads_the_balance_when_the_strategy_returns_none() {
    let s = setup(&[1]);
    s.set_liquidity(Some(&s.strategies[0][0]));
    s.strategies[0][0].set_mode(&Mode::NoDepositResult);
    let result = s.deposit(&[UNIT], true);
    assert_eq!(result.2, investments(&s, &[Some(UNIT)]));
    assert_eq!(
        s.stored_report(&s.strategies[0][0].address).prev_balance,
        UNIT
    );
}

#[test]
fn each_asset_has_its_own_liquidity_strategy() {
    let s = setup(&[2, 2]);
    let asset_1 = &s.test.token_1.address;
    s.set_liquidity(Some(&s.strategies[0][1]));
    s.vault.set_liquidity_strategy(
        &s.test.manager,
        asset_1,
        &Some(s.strategies[1][0].address.clone()),
    );
    s.deposit(&[10 * UNIT, 30 * UNIT], true);
    assert_eq!(s.balance(&s.strategies[0][1]), 10 * UNIT);
    assert_eq!(s.balance(&s.strategies[1][0]), 30 * UNIT);

    // One asset stays idle and the other is invested
    s.strategies[0][1].set_mode(&Mode::RefuseDeposit);
    s.deposit(&[10 * UNIT, 30 * UNIT], true);
    assert_eq!(s.idle(), 10 * UNIT);
    assert_eq!(s.balance(&s.strategies[1][0]), 60 * UNIT);

    let half = s.vault.total_supply() / 2;
    assert_eq!(s.withdraw(half), svec![s.env(), 10 * UNIT, 30 * UNIT]);
    assert_eq!(s.idle(), 0);
    assert_eq!(s.balance(&s.strategies[0][1]), 10 * UNIT);
    assert_eq!(s.balance(&s.strategies[1][0]), 30 * UNIT);
}

#[test]
fn withdrawal_uses_idle_then_liquidity_then_list_order() {
    let s = setup(&[3]);
    let [first, second, liquidity] = &s.strategies[0][..] else {
        unreachable!()
    };
    s.deposit(&[100 * UNIT], false);
    s.invest(first, 20 * UNIT);
    s.invest(second, 30 * UNIT);
    s.invest(liquidity, 40 * UNIT);
    s.set_liquidity(Some(liquidity));
    let left = || {
        (
            s.idle(),
            s.balance(liquidity),
            s.balance(first),
            s.balance(second),
        )
    };

    for (amount, expected) in [
        (5, (5, 40, 20, 30)),
        (15, (0, 30, 20, 30)),
        (35, (0, 0, 15, 30)),
        (20, (0, 0, 0, 25)),
    ] {
        assert_eq!(s.withdraw(amount * UNIT).get(0), Some(amount * UNIT));
        let (idle, a, b, c) = expected;
        assert_eq!(left(), (idle * UNIT, a * UNIT, b * UNIT, c * UNIT));
    }
    s.withdraw(25 * UNIT - 1000);
    assert_eq!(left(), (0, 0, 0, 1000));
}

#[test]
fn withdrawal_can_use_every_strategy_at_once() {
    let s = setup(&[3]);
    s.deposit(&[100 * UNIT], false);
    for strategy in &s.strategies[0] {
        s.invest(strategy, 30 * UNIT);
    }
    s.set_liquidity(Some(&s.strategies[0][1]));
    assert_eq!(s.withdraw(95 * UNIT).get(0), Some(95 * UNIT));
    assert_eq!(s.balance(&s.strategies[0][2]), 5 * UNIT);
}

#[test]
fn paused_strategy_still_pays() {
    let s = setup(&[2]);
    let liquidity = &s.strategies[0][1];
    s.set_liquidity(Some(liquidity));
    s.deposit(&[100 * UNIT], true);
    s.vault.pause_strategy(&liquidity.address, &s.test.manager);
    assert_eq!(s.withdraw(60 * UNIT).get(0), Some(60 * UNIT));
    assert_eq!(s.balance(liquidity), 40 * UNIT);
}

#[test]
fn withdrawal_reverts_when_a_strategy_does_not_pay() {
    let s = setup(&[2]);
    let [first, liquidity] = &s.strategies[0][..] else {
        unreachable!()
    };
    s.deposit(&[100 * UNIT], false);
    s.invest(first, 50 * UNIT);
    s.invest(liquidity, 50 * UNIT);
    s.set_liquidity(Some(liquidity));
    first.set_mode(&Mode::FailWithdraw);
    let state = s.state();

    let min = svec![s.env(), 0];
    assert_eq!(
        s.vault.try_withdraw(&(80 * UNIT), &min, &s.user),
        Err(Ok(ContractError::StrategyWithdrawError))
    );
    assert_eq!(s.state(), state);
    assert_eq!(s.balance(liquidity), 50 * UNIT);

    // What the liquidity strategy covers on its own is paid
    assert_eq!(s.withdraw(50 * UNIT).get(0), Some(50 * UNIT));
}

#[test]
fn nothing_changes_while_a_balance_cannot_be_read() {
    let s = setup(&[2]);
    let [first, second] = &s.strategies[0][..] else {
        unreachable!()
    };
    s.deposit(&[100 * UNIT], false);
    s.invest(first, 30 * UNIT);
    s.set_liquidity(Some(second));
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
fn deposit_invests_only_its_amount() {
    let s = setup(&[1]);
    s.set_liquidity(Some(&s.strategies[0][0]));
    s.deposit(&[100 * UNIT], false);
    s.deposit(&[10 * UNIT], true);
    assert_eq!(s.idle(), 100 * UNIT);
    assert_eq!(s.balance(&s.strategies[0][0]), 10 * UNIT);
}

/// A vault with 100 idle and a strategy with 20 of locked fees and a balance of 5.
fn below_the_locked_fee<'a>() -> Setup<'a> {
    let s = setup(&[1]);
    let strategy = &s.strategies[0][0];
    s.deposit(&[200 * UNIT], false);
    s.invest(strategy, 100 * UNIT);
    s.gain(strategy, 100 * UNIT);
    s.refresh();
    assert_eq!(
        s.stored_report(&s.strategies[0][0].address).locked_fee,
        20 * UNIT
    );
    s.lose(strategy, 195 * UNIT);
    s
}

#[test]
fn balance_below_the_locked_fee_counts_as_zero() {
    let s = below_the_locked_fee();
    let funds = s.vault.fetch_total_managed_funds().get(0).unwrap();
    assert_eq!((funds.total_amount, funds.invested_amount), (100 * UNIT, 0));

    // 200 shares are worth 100
    assert_eq!(s.deposit(&[10 * UNIT], false).1, 20 * UNIT);
    assert_eq!(s.withdraw(20 * UNIT).get(0), Some(10 * UNIT));
}

#[test]
fn new_investments_do_not_pay_earlier_fees() {
    let s = below_the_locked_fee();
    let strategy = &s.strategies[0][0];
    s.set_liquidity(Some(strategy));
    s.deposit(&[50 * UNIT], true);
    assert_eq!(
        s.stored_report(&s.strategies[0][0].address).locked_fee,
        5 * UNIT
    );
    assert_eq!(
        s.vault
            .fetch_total_managed_funds()
            .get(0)
            .unwrap()
            .total_amount,
        150 * UNIT
    );
    s.vault.distribute_fees(&s.test.manager);
    assert_eq!(s.balance(strategy), 50 * UNIT);
}

#[test]
fn fees_pay_at_most_the_balance() {
    let s = below_the_locked_fee();
    let strategy = &s.strategies[0][0];
    let fees = s.vault.distribute_fees(&s.test.manager);
    assert_eq!(
        fees,
        svec![s.env(), (s.test.token_0.address.clone(), 5 * UNIT)]
    );
    assert_eq!(s.balance(strategy), 0);
    assert_eq!(s.stored_report(&s.strategies[0][0].address).locked_fee, 0);

    // Money invested later is not used for fees
    s.invest(strategy, 50 * UNIT);
    s.vault.distribute_fees(&s.test.manager);
    assert_eq!(s.balance(strategy), 50 * UNIT);
}

#[test]
fn fees_are_cleared_when_the_balance_is_zero() {
    let s = below_the_locked_fee();
    s.lose(&s.strategies[0][0], 5 * UNIT);
    assert_eq!(s.vault.distribute_fees(&s.test.manager).len(), 0);
    assert_eq!(s.stored_report(&s.strategies[0][0].address).locked_fee, 0);
}

#[test]
fn rescue_ends_at_zero() {
    // 40 of locked fees, and what is left in the strategy
    for left in [300, 45, 40, 25, 0] {
        let s = setup(&[1]);
        let strategy = &s.strategies[0][0];
        s.deposit(&[200 * UNIT], false);
        s.invest(strategy, 100 * UNIT);
        s.gain(strategy, 200 * UNIT);
        s.refresh();
        s.lose(strategy, (300 - left) * UNIT);

        s.vault.rescue(&strategy.address, &s.test.emergency_manager);

        let receivers = [
            &s.test.vault_fee_receiver,
            &s.test.defindex_protocol_receiver,
        ];
        let paid: i128 = receivers.iter().map(|r| s.test.token_0.balance(r)).sum();
        assert_eq!(paid, left.min(40) * UNIT);
        assert_eq!(s.idle(), 100 * UNIT + left * UNIT - paid);
        assert_eq!(s.balance(strategy), 0);
        assert_eq!(s.stored_report(&s.strategies[0][0].address).locked_fee, 0);
        // It can be removed once the rescue moved its funds
        let result = s.vault.try_remove_strategy(&strategy.address);
        assert_eq!(result.is_ok(), left > 40);
    }
}

#[test]
fn recovering_a_loss_is_not_a_gain() {
    for invest in [false, true] {
        let s = setup(&[1]);
        let strategy = &s.strategies[0][0];
        s.set_liquidity(Some(strategy));
        s.deposit(&[1_000 * UNIT], true);

        // A deposit in between does not change what the vault has to earn back
        s.lose(strategy, 100 * UNIT);
        s.deposit(&[90 * UNIT], invest);
        assert_eq!(
            s.stored_report(&strategy.address).gains_or_losses,
            -100 * UNIT
        );
        s.gain(strategy, 100 * UNIT);
        s.refresh();
        assert_eq!(s.stored_report(&strategy.address).locked_fee, 0);

        // Only what comes after pays the 20% fee
        s.gain(strategy, 50 * UNIT);
        s.refresh();
        assert_eq!(s.stored_report(&strategy.address).locked_fee, 10 * UNIT);
    }
}

#[test]
fn recorded_gains_pay_fees_after_an_investment() {
    for report_first in [false, true] {
        let s = setup(&[1]);
        let strategy = &s.strategies[0][0];
        s.deposit(&[1_100 * UNIT], false);
        s.invest(strategy, 1_000 * UNIT);
        s.gain(strategy, 50 * UNIT);
        if report_first {
            s.vault.report();
        }
        s.invest(strategy, 100 * UNIT);
        assert_eq!(
            s.stored_report(&strategy.address).gains_or_losses,
            50 * UNIT
        );
        s.refresh();
        assert_eq!(s.stored_report(&strategy.address).locked_fee, 10 * UNIT);
    }
}

/// Someone else invests in the strategy at a price that rounds the next investment down by one.
fn round_down(s: &Setup, strategy: &MockStrategyClient) {
    let other = Address::generate(s.env());
    s.test.token_0_admin_client.mint(&other, &(100 * UNIT));
    strategy.deposit(&(100 * UNIT), &other);
    s.gain(strategy, 21);
}

fn fees_paid(s: &Setup) -> i128 {
    let receivers = [
        &s.test.vault_fee_receiver,
        &s.test.defindex_protocol_receiver,
    ];
    receivers.iter().map(|r| s.test.token_0.balance(r)).sum()
}

#[test]
fn rebalance_invests_without_paying_earlier_fees() {
    let s = below_the_locked_fee();
    let strategy = &s.strategies[0][0];
    s.invest(strategy, 50 * UNIT);

    // The 5 that were left pay the fees, and the 50 invested stay
    assert_eq!(fees_paid(&s), 5 * UNIT);
    assert_eq!(s.balance(strategy), 50 * UNIT);
    let funds = s.vault.fetch_total_managed_funds().get(0).unwrap();
    assert_eq!(funds.total_amount, 100 * UNIT);
}

#[test]
fn investing_keeps_the_locked_fee_of_a_strategy() {
    for rounds in [false, true] {
        let s = setup(&[1]);
        let strategy = &s.strategies[0][0];
        s.set_liquidity(Some(strategy));
        s.deposit(&[200 * UNIT], false);
        s.invest(strategy, 100 * UNIT);
        s.gain(strategy, 100 * UNIT);
        if rounds {
            round_down(&s, strategy);
        }
        s.refresh();
        let report = s.stored_report(&strategy.address);
        assert!(report.locked_fee >= 20 * UNIT);

        // The unit that is rounded away is a loss of the vault, not of the fees
        s.deposit(&[30 * UNIT], true);
        let invested = s.stored_report(&strategy.address);
        assert_eq!(invested.locked_fee, report.locked_fee);
        assert_eq!(invested.gains_or_losses, -(rounds as i128));
        assert_eq!(
            invested.prev_balance,
            report.prev_balance + 30 * UNIT - rounds as i128
        );

        s.invest(strategy, 50 * UNIT);
        assert_eq!(fees_paid(&s), report.locked_fee);
        assert_eq!(s.stored_report(&strategy.address).locked_fee, 0);
    }
}

#[test]
fn rounding_lowers_a_locked_fee_equal_to_the_balance() {
    let s = below_the_locked_fee();
    let strategy = &s.strategies[0][0];
    round_down(&s, strategy);
    s.refresh();
    let before = s.balance(strategy);
    assert_eq!(s.stored_report(&strategy.address).locked_fee, before);

    s.invest(strategy, 50 * UNIT);
    assert_eq!(fees_paid(&s), before - 1);
}
