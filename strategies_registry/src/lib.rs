#![no_std]
//! The list of strategies that DeFindex vaults can add.
use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, symbol_short, Address, Env, Symbol, Vec,
};

const DAY_IN_LEDGERS: u32 = 17280;
const INSTANCE_BUMP_AMOUNT: u32 = 30 * DAY_IN_LEDGERS;
const INSTANCE_LIFETIME_THRESHOLD: u32 = INSTANCE_BUMP_AMOUNT - DAY_IN_LEDGERS;

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum RegistryError {
    AlreadyListed = 501,
    NotListed = 502,
    NoPendingOwner = 503,
}

#[contracttype]
enum DataKey {
    Owner,
    PendingOwner,
    Strategies,
}

fn get_strategies(e: &Env) -> Vec<Address> {
    let storage = e.storage().instance();
    storage.extend_ttl(INSTANCE_LIFETIME_THRESHOLD, INSTANCE_BUMP_AMOUNT);
    storage.get(&DataKey::Strategies).unwrap_or(Vec::new(e))
}

fn get_owner(e: &Env) -> Address {
    e.storage().instance().get(&DataKey::Owner).unwrap()
}

fn emit(e: &Env, name: Symbol, address: Address) {
    e.events().publish(("StrategiesRegistry", name), address);
}

#[contract]
pub struct StrategiesRegistry;

#[contractimpl]
impl StrategiesRegistry {
    pub fn __constructor(e: Env, owner: Address) {
        e.storage().instance().set(&DataKey::Owner, &owner);
    }

    /// Lists a strategy. Owner only.
    pub fn register(e: Env, strategy: Address) -> Result<(), RegistryError> {
        get_owner(&e).require_auth();
        let mut strategies = get_strategies(&e);
        if strategies.contains(&strategy) {
            return Err(RegistryError::AlreadyListed);
        }
        strategies.push_back(strategy.clone());
        e.storage()
            .instance()
            .set(&DataKey::Strategies, &strategies);
        emit(&e, symbol_short!("register"), strategy);
        Ok(())
    }

    /// Takes a strategy off the list. Vaults that already use it keep it. Owner only.
    pub fn unregister(e: Env, strategy: Address) -> Result<(), RegistryError> {
        get_owner(&e).require_auth();
        let mut strategies = get_strategies(&e);
        let index = strategies
            .first_index_of(&strategy)
            .ok_or(RegistryError::NotListed)?;
        strategies.remove(index);
        e.storage()
            .instance()
            .set(&DataKey::Strategies, &strategies);
        emit(&e, Symbol::new(&e, "unregister"), strategy);
        Ok(())
    }

    /// Returns whether a strategy is listed.
    pub fn is_listed(e: Env, strategy: Address) -> bool {
        get_strategies(&e).contains(&strategy)
    }

    /// Returns every listed strategy.
    pub fn strategies(e: Env) -> Vec<Address> {
        get_strategies(&e)
    }

    /// Returns the owner.
    pub fn owner(e: Env) -> Address {
        get_owner(&e)
    }

    /// Proposes a new owner, who takes over with `accept_owner`. Owner only.
    pub fn propose_owner(e: Env, new_owner: Address) {
        get_owner(&e).require_auth();
        e.storage()
            .instance()
            .set(&DataKey::PendingOwner, &new_owner);
        emit(&e, symbol_short!("proposed"), new_owner);
    }

    /// Makes the proposed owner the owner. Proposed owner only.
    pub fn accept_owner(e: Env) -> Result<(), RegistryError> {
        let storage = e.storage().instance();
        let new_owner: Address = storage
            .get(&DataKey::PendingOwner)
            .ok_or(RegistryError::NoPendingOwner)?;
        new_owner.require_auth();
        storage.set(&DataKey::Owner, &new_owner);
        storage.remove(&DataKey::PendingOwner);
        emit(&e, symbol_short!("owner"), new_owner);
        Ok(())
    }
}

mod test;
