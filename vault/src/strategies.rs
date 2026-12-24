use defindex_strategy_core::DeFindexStrategyClient;
use soroban_sdk::auth::{ContractContext, InvokerContractAuthEntry, SubContractInvocation};
use soroban_sdk::{vec, Address, Env, IntoVal, String, Symbol, panic_with_error};

use crate::constants::{MAX_STRATEGIES, STRATEGIES_REGISTRY};
use crate::report::Report;
use crate::storage::{get_report, remove_report, set_report};
use crate::{
    storage::{get_asset, get_assets, get_total_assets, set_asset},
    ContractError,
};

use common::models::{AssetStrategySet, Strategy};

pub fn get_strategy_client(e: &Env, address: Address) -> DeFindexStrategyClient {
    DeFindexStrategyClient::new(&e, &address)
}

/// Finds the asset corresponding to the given strategy address.
pub fn get_strategy_asset(
    e: &Env,
    strategy_address: &Address,
) -> Result<AssetStrategySet, ContractError> {
    let assets = get_assets(e)?;

    for asset in assets.iter() {
        if asset
            .strategies
            .iter()
            .any(|strategy| &strategy.address == strategy_address)
        {
            return Ok(asset);
        }
    }

    Err(ContractError::StrategyNotFound)
}

// /// Finds the AssetStrategySet corresponding to the given asset address.
// pub fn get_asset_allocation_from_address(
//     e: &Env,
//     asset_address: Address,
// ) -> Result<AssetStrategySet, ContractError> {
//     let assets = get_assets(e);

//     for asset in assets.iter() {
//         if asset.address == asset_address {
//             return Ok(asset);
//         }
//     }

//     Err(ContractError::AssetNotFound)
// }

/// Finds the strategy struct corresponding to the given strategy address within the given asset.
pub fn get_strategy_struct(
    strategy_address: &Address,
    asset: &AssetStrategySet,
) -> Result<Strategy, ContractError> {
    asset
        .strategies
        .iter()
        .find(|strategy| &strategy.address == strategy_address)
        .ok_or(ContractError::StrategyNotFound)
}

/// Pauses a strategy by setting its `paused` field to `true`.
/// Finds the asset that contains the strategy and updates the storage.
pub fn pause_strategy(e: &Env, strategy_address: Address) -> Result<(), ContractError> {
    let total_assets = get_total_assets(e)?;

    // Iterate through all assets to find the one that contains the strategy
    for i in 0..total_assets {
        let mut asset = get_asset(e, i)?;

        // Check if this asset contains the strategy
        for (j, strategy) in asset.strategies.iter().enumerate() {
            if strategy.address == strategy_address {
                // Pause the strategy by modifying its `paused` field
                let mut updated_strategy = strategy.clone();
                updated_strategy.paused = true;

                // Update the strategy in the asset
                asset.strategies.set(j as u32, updated_strategy);

                // Save the updated asset back into storage
                set_asset(e, i, &asset);

                return Ok(());
            }
        }
    }

    // If no strategy is found, return an error
    Err(ContractError::StrategyNotFound)
}

/// Unpauses a strategy by setting its `paused` field to `false`.
/// Finds the asset that contains the strategy and updates the storage.
pub fn unpause_strategy(e: &Env, strategy_address: Address) -> Result<(), ContractError> {
    let total_assets = get_total_assets(e)?;

    // Iterate through all assets to find the one that contains the strategy
    for i in 0..total_assets {
        let mut asset = get_asset(e, i)?;

        // Check if this asset contains the strategy
        for (j, strategy) in asset.strategies.iter().enumerate() {
            if strategy.address == strategy_address {
                // Unpause the strategy by modifying its `paused` field
                let mut updated_strategy = strategy.clone();
                updated_strategy.paused = false;

                // Update the strategy in the asset
                asset.strategies.set(j as u32, updated_strategy);

                // Save the updated asset back into storage
                set_asset(e, i, &asset);

                return Ok(());
            }
        }
    }

    // If no strategy is found, return an error
    Err(ContractError::StrategyNotFound)
}

pub fn unwind_from_strategy(
    e: &Env,
    strategy_address: &Address,
    amount: &i128,
    to: &Address,
) -> Result<i128, ContractError> {
    let strategy_client = get_strategy_client(e, strategy_address.clone());
       
    match strategy_client.try_withdraw(amount, &e.current_contract_address(), to) {
        Ok(Ok(result)) => Ok(result),
        Ok(Err(_)) | Err(_) => Err(ContractError::StrategyWithdrawError),
    }
}

pub fn invest_in_strategy(
    e: &Env,
    asset_address: &Address,
    strategy_address: &Address,
    amount: &i128,
) -> Result<Report, ContractError> {
    let strategy_client = get_strategy_client(&e, strategy_address.clone());
    let mut report = get_report(e, strategy_address);

    e.authorize_as_current_contract(vec![
        &e,
        InvokerContractAuthEntry::Contract(SubContractInvocation {
            context: ContractContext {
                contract: asset_address.clone(),
                fn_name: Symbol::new(&e, "transfer"),
                args: (
                    e.current_contract_address(),
                    strategy_address,
                    amount.clone(),
                )
                    .into_val(e),
            },
            sub_invocations: vec![&e],
        }),
    ]);

    let strategy_funds = strategy_client.deposit(amount, &e.current_contract_address());

    // Reports
    // Store Strategy invested funds for reports
    report.gains_or_losses = strategy_funds
        .checked_sub(report.prev_balance)
        .unwrap_or_else(|| panic_with_error!(e, ContractError::ArithmeticError))
        .checked_sub(*amount)
        .unwrap_or_else(|| panic_with_error!(e, ContractError::ArithmeticError));
    report.prev_balance = strategy_funds;
    set_report(e, strategy_address, &report);

    Ok(report)
}

/// Adds a strategy listed in the registry to its asset. Returns the asset.
pub fn add_strategy(
    e: &Env,
    strategy_address: &Address,
    name: &String,
) -> Result<Address, ContractError> {
    let is_listed: bool = e.invoke_contract(
        &Address::from_str(e, STRATEGIES_REGISTRY),
        &Symbol::new(e, "is_listed"),
        vec![e, strategy_address.to_val()],
    );
    if !is_listed {
        return Err(ContractError::StrategyNotListed);
    }

    let strategy_client = get_strategy_client(e, strategy_address.clone());
    let asset_address = strategy_client.asset();

    for i in 0..get_total_assets(e)? {
        let mut asset = get_asset(e, i)?;
        if asset.address != asset_address {
            continue;
        }
        if get_strategy_struct(strategy_address, &asset).is_ok() {
            return Err(ContractError::DuplicatedStrategy);
        }
        if asset.strategies.len() >= MAX_STRATEGIES {
            return Err(ContractError::WrongStrategiesLength);
        }
        if strategy_client.balance(&e.current_contract_address()) != 0 {
            return Err(ContractError::StrategyNotEmpty);
        }
        // First in the list: deposits and withdrawals leave the rounding remainder to the last
        // strategy, which has to hold funds
        asset.strategies.push_front(Strategy {
            address: strategy_address.clone(),
            name: name.clone(),
            paused: false,
        });
        set_asset(e, i, &asset);

        return Ok(asset_address);
    }

    Err(ContractError::StrategyDoesNotSupportAsset)
}

/// Removes a strategy with no balance and nothing left in its report, which is deleted.
/// Returns the asset and the removed strategy.
pub fn remove_strategy(
    e: &Env,
    strategy_address: &Address,
) -> Result<(Address, Strategy), ContractError> {
    for i in 0..get_total_assets(e)? {
        let mut asset = get_asset(e, i)?;
        let Some(j) = asset.strategies.iter().position(|s| &s.address == strategy_address) else {
            continue;
        };
        let balance = get_strategy_client(e, strategy_address.clone())
            .balance(&e.current_contract_address());
        let report = get_report(e, strategy_address);
        if balance != 0 || report.prev_balance != 0 || report.gains_or_losses != 0 {
            return Err(ContractError::StrategyNotEmpty);
        }
        let strategy = asset.strategies.get_unchecked(j as u32);
        asset.strategies.remove(j as u32);
        set_asset(e, i, &asset);
        remove_report(e, strategy_address);

        return Ok((asset.address, strategy));
    }

    Err(ContractError::StrategyNotFound)
}
