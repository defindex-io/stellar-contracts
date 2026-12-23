extern crate std;
use soroban_sdk::{testutils::Address as _, vec as svec, Address, Vec};

use super::strategy_management::{name, setup, Setup, UNIT};
use crate::constants::MAX_STRATEGIES;
use crate::test::defindex_vault::Instruction;
use crate::test::mock_strategy::{MockStrategyClient, Mode};

const STEPS: u32 = 120;
/// Each step touches at most every strategy, and each one can round one stroop away.
const ROUNDING: i128 = 2 * MAX_STRATEGIES as i128;

struct Random(u64);

impl Random {
    fn below(&mut self, limit: i128) -> i128 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 1) as i128 % limit.max(1)
    }

    /// A number from 1 to `limit`, which is `limit` itself one time in five.
    fn amount(&mut self, limit: i128) -> i128 {
        if self.below(5) == 0 {
            limit
        } else {
            1 + self.below(limit)
        }
    }

    fn pick<'b, T>(&mut self, items: &'b [T]) -> &'b T {
        &items[self.below(items.len() as i128) as usize]
    }
}

struct Run<'a> {
    s: Setup<'a>,
    random: Random,
    users: std::vec::Vec<Address>,
    /// The strategies in the vault
    current: std::vec::Vec<Address>,
    minted: i128,
    /// Every strategy ever used, to account for all the tokens
    all: std::vec::Vec<Address>,
}

impl<'a> Run<'a> {
    fn new(seed: u64) -> Self {
        let s = setup(&[2]);
        let users: std::vec::Vec<_> = (0..3).map(|_| Address::generate(s.env())).collect();
        for user in &users {
            s.test.token_0_admin_client.mint(user, &(1_000 * UNIT));
        }
        let current: std::vec::Vec<_> = s.strategies[0].iter().map(|s| s.address.clone()).collect();
        let mut run = Run {
            random: Random(seed),
            minted: 3_000 * UNIT,
            all: std::vec![],
            current,
            users,
            s,
        };
        for strategy in run.current.clone() {
            run.share(&strategy);
        }
        run
    }

    /// Someone else invests in the strategy too, so that its shares round.
    fn share(&mut self, strategy: &Address) {
        let amount = 1_000 + self.random.below(UNIT);
        let other = Address::generate(self.s.env());
        self.s.test.token_0_admin_client.mint(&other, &(amount + 7));
        self.client(strategy).deposit(&amount, &other);
        self.s.test.token_0.transfer(&other, strategy, &7);
        self.minted += amount + 7;
        self.all.push(strategy.clone());
    }

    /// Total assets net of locked fees, and total shares.
    fn totals(&self) -> (i128, i128) {
        let funds = self.s.vault.fetch_total_managed_funds().get(0).unwrap();
        (funds.total_amount, self.s.vault.total_supply())
    }

    fn client(&self, strategy: &Address) -> MockStrategyClient<'a> {
        MockStrategyClient::new(self.s.env(), strategy)
    }

    fn step(&mut self) {
        // Fees on earlier gains are locked first, so that they are not part of the step
        if self.s.vault.total_supply() > 0 {
            self.s.refresh();
        }
        let (assets, supply) = self.totals();
        for strategy in &self.current {
            let locked_fee = self.s.stored_report(strategy).locked_fee;
            assert!(locked_fee <= self.client(strategy).balance(&self.s.vault.address));
        }
        let user = self.random.pick(&self.users).clone();
        let strategy = (!self.current.is_empty())
            .then(|| self.random.pick(&self.current).clone())
            .map(|strategy| self.client(&strategy));

        let mut keeps_price = true;
        match (self.random.below(14), strategy) {
            (0..=3, _) => self.deposit(&user),
            (4..=6, _) => self.withdraw(&user),
            (7, Some(strategy)) => {
                let caller = &self.s.test.rebalance_manager;
                let new = (self.random.below(5) != 0).then_some(strategy.address);
                let asset = &self.s.test.token_0.address;
                self.s.vault.set_liquidity_strategy(caller, asset, &new);
            }
            (8, Some(strategy)) => self.rebalance(&strategy),
            (9, Some(strategy)) => {
                self.s.vault.rescue(&strategy.address, &self.s.test.manager);
                self.s
                    .vault
                    .unpause_strategy(&strategy.address, &self.s.test.manager);
                assert_eq!(strategy.balance(&self.s.vault.address), 0);
            }
            (10, Some(strategy)) => self.remove(&strategy),
            (11, Some(strategy)) => {
                let held = self.s.test.token_0.balance(&strategy.address);
                let amount = self.random.amount(held / 10 + 1);
                if self.random.below(4) == 0 {
                    // One loss in three takes almost everything
                    let all = self.random.below(3) == 0;
                    let amount = if all {
                        held - 1 - self.random.below(9)
                    } else {
                        amount
                    };
                    let amount = amount.clamp(0, held);
                    self.s.lose(&strategy, amount);
                    self.minted -= amount;
                } else {
                    self.s.gain(&strategy, amount);
                    self.minted += amount;
                }
                keeps_price = false;
            }
            (12, Some(strategy)) => {
                let mode =
                    *self
                        .random
                        .pick(&[Mode::Normal, Mode::RefuseDeposit, Mode::FailDeposit]);
                strategy.set_mode(&mode);
            }
            _ => self.add(),
        }

        self.check_sums();
        let (assets_after, supply_after) = self.totals();
        if keeps_price && supply > 0 {
            // The price per share only moves by rounding
            let expected = assets * supply_after;
            let allowance = ROUNDING * supply;
            assert!(assets_after * supply + allowance >= expected);
        }
    }

    fn deposit(&mut self, user: &Address) {
        let (assets, supply) = self.totals();
        let balance = self.s.test.token_0.balance(user);
        if balance < 2_000 || (supply > 0 && assets == 0) {
            return;
        }
        let amount = 2_000 + self.random.below((balance - 2_000) / 4);
        let amounts = svec![self.s.env(), amount];
        let invest = self.random.below(4) != 0;
        let idle = self.s.test.token_0.balance(&self.s.vault.address);
        let expected = if supply == 0 {
            amount
        } else {
            amount * supply / assets
        };
        if expected == 0 {
            return;
        }

        let (_, shares, investments) = self.s.vault.deposit(&amounts, &amounts, user, &invest);

        assert_eq!(shares, expected);
        // What the result says was invested is what left the idle funds
        let mut invested = 0;
        for allocation in investments.into_iter().flatten().flatten() {
            for strategy in allocation.strategy_allocations.iter().flatten() {
                invested += strategy.amount;
            }
        }
        let idle_after = self.s.test.token_0.balance(&self.s.vault.address);
        assert_eq!(idle_after, idle + amount - invested);
    }

    fn withdraw(&mut self, user: &Address) {
        let shares = self.s.vault.balance(user);
        if shares == 0 {
            return;
        }
        let shares = self.random.amount(shares);
        let (assets, supply) = self.totals();
        let expected = shares * assets / supply;
        let balance = self.s.test.token_0.balance(user);
        let min = svec![self.s.env(), 0];

        assert_eq!(
            self.s.vault.withdraw(&shares, &min, user).get(0),
            Some(expected)
        );

        assert_eq!(self.s.test.token_0.balance(user), balance + expected);
    }

    fn rebalance(&mut self, strategy: &MockStrategyClient) {
        let address = strategy.address.clone();
        let index = self.current.iter().position(|s| *s == address).unwrap() as u32;
        let funds = self.s.vault.fetch_total_managed_funds().get(0).unwrap();
        let invested = funds.strategy_allocations.get(index).unwrap().amount;
        let instruction = if invested > 0 && self.random.below(2) == 0 {
            Instruction::Unwind(address, self.random.amount(invested))
        } else if funds.idle_amount > 0 && self.s.test.token_0.balance(&address) > 0 {
            strategy.set_mode(&Mode::Normal);
            Instruction::Invest(address, self.random.amount(funds.idle_amount))
        } else {
            return;
        };
        let instructions = Vec::from_array(self.s.env(), [instruction]);
        self.s
            .vault
            .rebalance(&self.s.test.rebalance_manager, &instructions);
    }

    fn add(&mut self) {
        let strategy = self.s.listed_strategy();
        self.share(&strategy.address);
        let result = self
            .s
            .vault
            .try_add_strategy(&strategy.address, &name(self.s.env()));
        assert_eq!(result.is_ok(), self.current.len() < MAX_STRATEGIES as usize);
        if result.is_ok() {
            self.current.push(strategy.address);
        }
    }

    fn remove(&mut self, strategy: &MockStrategyClient) {
        let report = self.s.stored_report(&strategy.address);
        let is_empty = strategy.balance(&self.s.vault.address) == 0
            && report.prev_balance == 0
            && report.gains_or_losses == 0;
        let result = self.s.vault.try_remove_strategy(&strategy.address);
        assert_eq!(result.is_ok(), is_empty);
        if is_empty {
            self.current.retain(|s| *s != strategy.address);
        }
    }

    fn check_sums(&self) {
        let token = &self.s.test.token_0;
        let vault = &self.s.vault.address;
        let funds = self.s.vault.fetch_total_managed_funds().get(0).unwrap();

        // Idle plus strategies is what the vault reports
        assert_eq!(funds.idle_amount, token.balance(vault));
        assert_eq!(
            funds.strategy_allocations.len() as usize,
            self.current.len()
        );
        let mut invested = 0;
        for (i, strategy) in self.current.iter().enumerate() {
            let allocation = funds.strategy_allocations.get(i as u32).unwrap();
            let locked_fee = self.s.stored_report(strategy).locked_fee;
            let balance = self.client(strategy).balance(vault);
            assert_eq!(allocation.strategy_address, *strategy);
            assert_eq!(allocation.amount, (balance - locked_fee).max(0));
            invested += allocation.amount;
        }
        assert_eq!(funds.invested_amount, invested);
        assert_eq!(funds.total_amount, funds.idle_amount + invested);

        // No strategy outside the vault holds its funds
        for strategy in &self.all {
            let in_vault = self.current.contains(strategy);
            assert!(in_vault || self.client(strategy).balance(vault) == 0);
        }

        // Every token is somewhere, and every share has an owner
        let receivers = [
            &self.s.test.vault_fee_receiver,
            &self.s.test.defindex_protocol_receiver,
        ];
        let holders = receivers.into_iter().chain(&self.users).chain([vault]);
        let held: i128 = holders.chain(&self.all).map(|a| token.balance(a)).sum();
        assert_eq!(held, self.minted);
        let shares: i128 = self
            .users
            .iter()
            .chain([vault])
            .map(|u| self.s.vault.balance(u))
            .sum();
        assert_eq!(shares, self.s.vault.total_supply());
    }
}

fn run(seed: u64) {
    let mut run = Run::new(seed);
    for step in 0..STEPS {
        std::println!("seed {seed}, step {step}");
        run.step();
    }
    // Everyone leaves
    for user in run.users.clone() {
        let shares = run.s.vault.balance(&user);
        if shares > 0 {
            run.s.vault.withdraw(&shares, &svec![run.s.env(), 0], &user);
            run.check_sums();
        }
    }
}

#[test]
fn random_operations_keep_the_sums_1() {
    run(0x9E37_79B9_7F4A_7C15);
}

#[test]
fn random_operations_keep_the_sums_2() {
    run(0xD1B5_4A32_D192_ED03);
}

#[test]
fn random_operations_keep_the_sums_3() {
    run(0x2545_F491_4F6C_DD1D);
}
