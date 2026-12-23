use soroban_sdk::{
    contract, contractimpl, contracttype, symbol_short, token::TokenClient, Address, Env, IntoVal,
    Val,
};

/// How the strategy answers.
#[contracttype]
#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Normal,
    /// `balance` fails
    NoBalance,
    /// `balance` returns 0
    ZeroBalance,
    /// `deposit` fails before moving the funds
    RefuseDeposit,
    /// `deposit` fails after moving the funds
    FailDeposit,
    /// `deposit` works but returns no balance
    NoDepositResult,
    /// `withdraw` fails
    FailWithdraw,
}

#[contracttype]
enum DataKey {
    Asset,
    Mode,
    Total,
    Shares(Address),
}

/// Share-based strategy that rounds against the caller. Its assets are the tokens it holds, so a
/// gain is a mint to it and a loss is a burn from it.
#[contract]
pub struct MockStrategy;

fn get_asset(e: &Env) -> TokenClient {
    TokenClient::new(e, &e.storage().instance().get(&DataKey::Asset).unwrap())
}

fn get_mode(e: &Env) -> Mode {
    e.storage()
        .instance()
        .get(&DataKey::Mode)
        .unwrap_or(Mode::Normal)
}

fn get_amount(e: &Env, key: &DataKey) -> i128 {
    e.storage().instance().get(key).unwrap_or(0)
}

fn add_shares(e: &Env, from: &Address, shares: i128) {
    for key in [DataKey::Total, DataKey::Shares(from.clone())] {
        e.storage()
            .instance()
            .set(&key, &(get_amount(e, &key) + shares));
    }
}

fn read_balance(e: &Env, from: &Address) -> i128 {
    let total = get_amount(e, &DataKey::Total);
    if total == 0 {
        return 0;
    }
    let held = get_asset(e).balance(&e.current_contract_address());
    get_amount(e, &DataKey::Shares(from.clone())) * held / total
}

#[contractimpl]
impl MockStrategy {
    pub fn __constructor(e: Env, asset: Address) {
        e.storage().instance().set(&DataKey::Asset, &asset);
    }

    pub fn set_mode(e: Env, mode: Mode) {
        e.storage().instance().set(&DataKey::Mode, &mode);
    }

    pub fn asset(e: Env) -> Address {
        get_asset(&e).address
    }

    pub fn deposit(e: Env, amount: i128, from: Address) -> Val {
        from.require_auth();
        let mode = get_mode(&e);
        assert!(mode != Mode::RefuseDeposit);
        let asset = get_asset(&e);
        let this = e.current_contract_address();
        let (held, total) = (asset.balance(&this), get_amount(&e, &DataKey::Total));
        let shares = if total == 0 {
            amount
        } else {
            amount * total / held
        };
        asset.transfer(&from, &this, &amount);
        assert!(mode != Mode::FailDeposit);
        add_shares(&e, &from, shares);
        if mode == Mode::NoDepositResult {
            return symbol_short!("none").to_val();
        }
        read_balance(&e, &from).into_val(&e)
    }

    pub fn withdraw(e: Env, amount: i128, from: Address, to: Address) -> i128 {
        from.require_auth();
        assert!(get_mode(&e) != Mode::FailWithdraw);
        let asset = get_asset(&e);
        let this = e.current_contract_address();
        let (held, total) = (asset.balance(&this), get_amount(&e, &DataKey::Total));
        let shares = (amount * total + held - 1) / held;
        assert!(shares <= get_amount(&e, &DataKey::Shares(from.clone())));
        add_shares(&e, &from, -shares);
        asset.transfer(&this, &to, &amount);
        read_balance(&e, &from)
    }

    pub fn balance(e: Env, from: Address) -> i128 {
        match get_mode(&e) {
            Mode::NoBalance => panic!(),
            Mode::ZeroBalance => 0,
            _ => read_balance(&e, &from),
        }
    }
}
