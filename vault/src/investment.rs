use soroban_sdk::{Env, Vec};

use crate::{
    models::{AssetInvestmentAllocation, CurrentAssetInvestmentAllocation, StrategyAllocation},
    storage::get_liquidity_strategy,
    strategies::try_invest_in_strategy,
};

/// Invests the deposited amount of each asset in its liquidity strategy.
///
/// An amount stays idle if its asset has no liquidity strategy, or if that strategy is paused or
/// its `deposit` fails.
///
/// # Arguments
/// - `e` - Reference to the current environment.
/// - `total_managed_funds` - The current allocation of funds for each asset and its strategies.
/// - `amounts` - The deposited amount of each asset, in the same order as `total_managed_funds`.
///
/// # Returns
/// - One entry per asset, `None` if its amount is 0. Each one lists every strategy of the asset,
///   with `None` where nothing was invested.
pub fn invest_in_liquidity_strategies(
    e: &Env,
    total_managed_funds: &Vec<CurrentAssetInvestmentAllocation>,
    amounts: &Vec<i128>,
) -> Vec<Option<AssetInvestmentAllocation>> {
    let mut asset_investments = Vec::new(e);

    for (current_asset_allocation, amount) in total_managed_funds.iter().zip(amounts.iter()) {
        if amount <= 0 {
            asset_investments.push_back(None);
            continue;
        }

        let asset = current_asset_allocation.asset;
        let liquidity_strategy = get_liquidity_strategy(e, &asset);
        let mut strategy_allocations = Vec::new(e);

        for allocation in current_asset_allocation.strategy_allocations.iter() {
            let invested = !allocation.paused
                && liquidity_strategy.as_ref() == Some(&allocation.strategy_address)
                && try_invest_in_strategy(e, &asset, &allocation.strategy_address, &amount);

            strategy_allocations.push_back(invested.then_some(StrategyAllocation {
                amount,
                ..allocation
            }));
        }

        asset_investments.push_back(Some(AssetInvestmentAllocation {
            asset,
            strategy_allocations,
        }));
    }

    asset_investments
}
