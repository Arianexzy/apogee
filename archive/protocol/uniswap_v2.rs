use alloy::primitives::{Address, U256, utils::format_units};
use std::ops::{Add, Div, Mul, Sub};
use eyre::Result;

const DECIMALS: u8 = 18;

/// Uniswap V2 Pair structure
#[derive(Debug, Clone, Default)]
pub struct UniV2Pair {
    /// Pair contract address
    pub pair_address: Address,
    /// Token0 address
    pub token0: Address,
    /// Token1 address
    pub token1: Address,
    /// Reserves of token0
    pub reserve0: U256,
    /// Reserves of token1
    pub reserve1: U256,
}

pub async fn calculate_arbitrage(
    uniswap_pair: &UniV2Pair,
    sushi_pair: &UniV2Pair,
) -> Result<()> {
    println!("\n=== Arbitrage Calculation ===");
    println!("Uniswap Pair: {}", uniswap_pair.pair_address);
    println!("  - Reserve0: {}", format_units(uniswap_pair.reserve0, DECIMALS)?);
    println!("  - Reserve1: {}", format_units(uniswap_pair.reserve1, DECIMALS)?);

    println!("Sushi Pair: {}", sushi_pair.pair_address);
    println!("  - Reserve0: {}", format_units(sushi_pair.reserve0, DECIMALS)?);
    println!("  - Reserve1: {}", format_units(sushi_pair.reserve1, DECIMALS)?);

    let amount_in = get_amount_in(
        uniswap_pair.reserve0,
        uniswap_pair.reserve1,
        false, // is_weth0
        sushi_pair.reserve0,
        sushi_pair.reserve1,
    );

    let token0_amount_out = get_amount_out(uniswap_pair.reserve1, uniswap_pair.reserve0, amount_in);

    let token1_amount_out = get_amount_out(sushi_pair.reserve0, sushi_pair.reserve1, token0_amount_out);

    println!("\n=== Results ===");
    println!("Token1 amount in: {}", format_units(amount_in, DECIMALS)?);
    println!("Token0 amount out: {}", format_units(token0_amount_out, DECIMALS)?);
    println!("Token1 amount out: {}", format_units(token1_amount_out, DECIMALS)?);

    if token1_amount_out <= amount_in {
        println!("❌ No profit detected");
        return Ok(());
    }

    let profit = token1_amount_out - amount_in;
    println!("✅ Profit detected!");
    println!("Token1 profit: {}", format_units(profit, DECIMALS)?);

    // Calculate profit percentage
    let profit_basis_points = profit * U256::from(10000) / amount_in;
    let profit_percentage = profit_basis_points.to::<u64>() as f64 / 100.0;

    println!("Profit percentage: {:.4}%", profit_percentage);

    Ok(())
}

/// Get amount out for Uniswap V2 swap
fn get_amount_out(reserve_in: U256, reserve_out: U256, amount_in: U256) -> U256 {
    let amount_in_with_fee = amount_in * get_uniswap_fee();
    let numerator = amount_in_with_fee * reserve_out;
    let denominator = reserve_in * U256::from(1000) + amount_in_with_fee;
    numerator / denominator
}

/// Get optimal amount in for arbitrage between two pairs
fn get_amount_in(
    reserves00: U256,
    reserves01: U256,
    is_weth0: bool,
    reserves10: U256,
    reserves11: U256,
) -> U256 {
    let numerator = get_numerator(reserves00, reserves01, is_weth0, reserves10, reserves11);
    let denominator = get_denominator(reserves00, reserves01, is_weth0, reserves10, reserves11);
    numerator * U256::from(1000) / denominator
}

/// Calculate the numerator for optimal amount in
fn get_numerator(
    reserves00: U256,
    reserves01: U256,
    is_weth0: bool,
    reserves10: U256,
    reserves11: U256,
) -> U256 {
    if is_weth0 {
        let presqrt = get_uniswap_fee()
            .mul(get_uniswap_fee())
            .mul(reserves01)
            .mul(reserves10)
            .div(reserves11)
            .div(reserves00);
        sqrt(presqrt)
            .sub(U256::from(1000))
            .mul(reserves11)
            .mul(reserves00)
    } else {
        let presqrt = get_uniswap_fee()
            .mul(get_uniswap_fee())
            .mul(reserves00)
            .mul(reserves11)
            .div(reserves10)
            .div(reserves01);
        sqrt(presqrt)
            .sub(U256::from(1000))
            .mul(reserves10)
            .mul(reserves01)
    }
}

/// Calculate the denominator for optimal amount in
fn get_denominator(
    reserves00: U256,
    reserves01: U256,
    is_weth0: bool,
    reserves10: U256,
    reserves11: U256,
) -> U256 {
    if is_weth0 {
        get_uniswap_fee()
            .mul(reserves11)
            .mul(U256::from(1000))
            .add(get_uniswap_fee().mul(get_uniswap_fee()).mul(reserves01))
    } else {
        get_uniswap_fee()
            .mul(reserves10)
            .mul(U256::from(1000))
            .add(get_uniswap_fee().mul(get_uniswap_fee()).mul(reserves00))
    }
}

/// Get Uniswap V2 fee (997 out of 1000, i.e., 0.3% fee)
fn get_uniswap_fee() -> U256 {
    U256::from(997)
}

/// Calculate square root using Newton's method
fn sqrt(input: U256) -> U256 {
    if input == U256::ZERO {
        return U256::ZERO;
    }

    let mut z = (input + U256::from(1)) / U256::from(2);
    let mut y = input;
    while z < y {
        y = z;
        z = (input / z + z) / U256::from(2);
    }
    y
}

/// Calculate profit from arbitrage opportunity
pub fn calculate_profit(
    uniswap_pair: &UniV2Pair,
    sushi_pair: &UniV2Pair,
) -> Option<ArbitrageResult> {
    let amount_in = get_amount_in(
        uniswap_pair.reserve0,
        uniswap_pair.reserve1,
        false, // Assuming WETH is token1
        sushi_pair.reserve0,
        sushi_pair.reserve1,
    );

    let dai_amount_out = get_amount_out(uniswap_pair.reserve1, uniswap_pair.reserve0, amount_in);

    let weth_amount_out = get_amount_out(sushi_pair.reserve0, sushi_pair.reserve1, dai_amount_out);

    if weth_amount_out <= amount_in {
        return None;
    }

    let profit = weth_amount_out - amount_in;

    Some(ArbitrageResult {
        amount_in,
        dai_amount_out,
        weth_amount_out,
        profit,
        profitable: true,
    })
}

/// Result of arbitrage calculation
#[derive(Debug)]
pub struct ArbitrageResult {
    pub amount_in: U256,
    pub dai_amount_out: U256,
    pub weth_amount_out: U256,
    pub profit: U256,
    pub profitable: bool,
}

impl ArbitrageResult {
    /// Calculate profit percentage
    pub fn profit_percentage(&self) -> f64 {
        if self.amount_in == U256::ZERO {
            return 0.0;
        }
        let profit_basis_points = self.profit * U256::from(10000) / self.amount_in;
        profit_basis_points.to::<u64>() as f64 / 100.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy::primitives::{address, uint};

    fn get_test_uniswap_pair() -> UniV2Pair {
        UniV2Pair {
            pair_address: address!("A478c2975Ab1Ea89e8196811F51A7B7Ade33eB11"),
            token0: address!("6B175474E89094C44Da98b954EedeAC495271d0F"), // DAI
            token1: address!("C02aaA39b223FE8D0A0e5C4F27eAD9083C756Cc2"), // WETH
            reserve0: uint!(6227630995751221000110015_U256),
            reserve1: uint!(2634810784674972449382_U256),
        }
    }

    fn get_test_sushi_pair() -> UniV2Pair {
        UniV2Pair {
            pair_address: address!("C3D03e4F041Fd4cD388c549Ee2A29a9E5075882f"),
            token0: address!("6B175474E89094C44Da98b954EedeAC495271d0F"), // DAI
            token1: address!("C02aaA39b223FE8D0A0e5C4F27eAD9083C756Cc2"), // WETH
            reserve0: uint!(4314397529132715691120541_U256),
            reserve1: uint!(1845242683965617816423_U256),
        }
    }

    #[test]
    fn test_arbitrage_calculation() {
        let uniswap_pair = get_test_uniswap_pair();
        let sushi_pair = get_test_sushi_pair();

        let result = calculate_profit(&uniswap_pair, &sushi_pair);

        assert!(result.is_some());
        let result = result.unwrap();
        assert!(result.profitable);
        assert!(result.profit > U256::ZERO);
        assert!(result.profit_percentage() > 0.0);
    }

    #[test]
    fn test_get_amount_out() {
        let reserve_in = U256::from(1000);
        let reserve_out = U256::from(1000);
        let amount_in = U256::from(100);

        let amount_out = get_amount_out(reserve_in, reserve_out, amount_in);

        // Should be less than amount_in due to slippage and fees
        assert!(amount_out < amount_in);
        assert!(amount_out > U256::ZERO);
    }
}
