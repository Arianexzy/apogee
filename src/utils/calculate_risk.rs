/*
The goal of this script is to calculate the loss if the position stops out
*/

use std::f64;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BaseAsset {
    /// Base asset (USDC OR WETH) is token0
    Token0,
    /// Base asset is Token1
    Token1,
}

#[derive(Debug, Clone)]
pub struct PreTradeAnalysis {
    /// Initial position size in base asset
    pub initial_position_size: f64,
    /// How much base asset remains after stopping out
    pub final_base_at_stop: f64,
    /// Percentange loss if stopped out
    pub risk_percent: f64,
    /// Calculated liquidity
    pub liquidity: f64,
    /// initial position at entry
    pub initial_token0_amount: f64,
    pub initial_token1_amount: f64,
    /// Position amount at stop loss
    pub token0_amount_at_stop: f64,
    pub token1_amount_at_stop: f64,
    /// Which token is the base asset
    pub base_is: BaseAsset,
    /// Initial price conditions
    pub entry_price: f64,
    pub stop_price: f64,
    pub upper_price: f64,
}

/// API for calculating risk
pub fn calculate_risk(
    initial_position_size: f64,
    entry_price: f64,
    stop_price: f64,
    upper_price: f64,
    base_is_token0: bool,
) -> PreTradeAnalysis {
    let base_is = if base_is_token0 {
        BaseAsset::Token0
    } else {
        BaseAsset::Token1
    };

    let analysis = risk_calculator(
        initial_position_size,
        entry_price,
        stop_price,
        upper_price,
        base_is,
    );

    analysis
}

/// Calculates how much is being risked in a given position
/// Arguments here are priced in USDC, i.e. 1 Shit = 0.5 USDC
///
/// # Key Concept:
/// You're providing liquidity with either USDC or WETH as your "base"
/// and some volatile shitcoin as the other asset.
///
/// When the shitcoin dumps, you want to know:
/// "How much of my base asset (USDC/WETH) will I have left?"
///
/// # Arguments
/// * `initial_base` - Amount of base asset you're investing (USDC or WETH)
/// * `entry_price` - Entry price in NATURAL terms (base per shitcoin)
///                   Example: 0.05 means 1 SHIT = 0.05 USDC
/// * `stop_price` - Stop loss price (base per shitcoin)
///                  Example: 0.03 means stop when SHIT drops to $0.03
/// * `upper_price` - Upper range (base per shitcoin)
/// * `base_is` - Is your base asset (USDC/WETH) token0 or token1?
///
/// # Example 1: SHIT/USDC pair (SHIT=token0, USDC=token1)
/// ```
/// // Shitcoin trading at $0.05, you want to stop at $0.03
/// let analysis = calculate_shitcoin_stop_loss(
///     100.0,              // $100 USDC investment
///     0.05,               // Entry: $0.05 per SHIT
///     0.03,               // Stop: $0.03 per SHIT (40% drop)
///     0.07,               // Upper: $0.07 per SHIT
///     BaseAsset::Token1   // USDC is token1
/// );
/// println!("If stopped out: {:.2}%", analysis.stop_loss_percent);
/// ```
///
/// # Example 2: USDC/SHIT pair (USDC=token0, SHIT=token1)
/// ```
/// let analysis = calculate_shitcoin_stop_loss(
///     100.0,              // $100 USDC
///     0.05,               // $0.05 per SHIT
///     0.03,               // Stop at $0.03
///     0.07,               // Upper at $0.07
///     BaseAsset::Token0   // USDC is token0
/// );
/// ```
///
/// # Example 3: WETH/SHIT pair (using WETH as base)
/// ```
/// // Shitcoin at 0.0001 ETH, stop at 0.00005 ETH
/// let analysis = calculate_shitcoin_stop_loss(
///     1.0,                // 1 WETH investment
///     0.0001,             // Entry: 0.0001 ETH per SHIT
///     0.00005,            // Stop: 0.00005 ETH per SHIT
///     0.00015,            // Upper: 0.00015 ETH per SHIT
///     BaseAsset::Token0   // WETH is token0
/// );
/// println!("Will have {:.4} WETH", analysis.final_base_at_stop);
/// ```
fn risk_calculator(
    initial_position_size: f64,
    entry_price: f64,
    stop_price: f64,
    upper_price: f64,
    base_is: BaseAsset,
) -> PreTradeAnalysis {
    // STEP 1: Convert natural prices to Uniswap V3 prices
    //
    // Natural price = base per shitcoin (what you think in)
    // V3 price = token1 per token0 (what Uniswap uses)
    //
    // Case 1: Base is token0 (e.g., USDC/SHIT)
    //   Natural: USDC per SHIT
    //   V3: SHIT per USDC = 1 / natural
    //   When shitcoin dumps: natural ↓, V3 ↑
    //   Stop is at UPPER tick
    //
    // Case 2: Base is token1 (e.g., SHIT/USDC)
    //   Natural: USDC per SHIT
    //   V3: USDC per SHIT = natural (same!)
    //   When shitcoin dumps: natural ↓, V3 ↓
    //   Stop is at LOWER tick

    let (v3_entry, v3_stop_tick, v3_lower, v3_upper) = match base_is {
        BaseAsset::Token0 => {
            // Base is token0, shitcoin is token1
            // V3 price = token1/token0 = shitcoin/base = 1/natural
            // Lower natural price → higher V3 price
            // Stop loss is at UPPER tick (highest V3 price)
            let v3_entry = 1.0 / entry_price;
            let v3_lower = 1.0 / upper_price;
            let v3_upper = 1.0 / stop_price;

            (v3_entry, v3_upper, v3_lower, v3_upper)
        }
        BaseAsset::Token1 => {
            // Shitcoin is token0, base is token1
            // V3 price = token1/token0 = base/shitcoin = natural
            // Same direction as natural
            // Stop loss is at LOWER tick
            let v3_entry = entry_price;
            let v3_lower = stop_price;
            let v3_upper = upper_price;

            (v3_entry, v3_lower, v3_lower, v3_upper)
        }
    };

    // STEP 2: Convert to square roots. UniV3 math deals with prices in square roots
    let sqrt_v3_entry = v3_entry.sqrt();
    let sqrt_v3_lower = v3_lower.sqrt();
    let sqrt_v3_upper = v3_upper.sqrt();
    let sqrt_v3_stop = v3_stop_tick.sqrt();

    // STEP 3: Calculate liquidity from initial base amount
    let liquidity = match base_is {
        BaseAsset::Token0 => calculate_liquidity_base_is_token0(
            initial_position_size,
            sqrt_v3_entry,
            sqrt_v3_lower,
            sqrt_v3_upper,
        ),
        BaseAsset::Token1 => calculate_liquidity_base_is_token1(
            initial_position_size,
            sqrt_v3_entry,
            sqrt_v3_lower,
            sqrt_v3_upper,
        ),
    };

    // STEP 4: Calculate initial position entry
    let (initial_token0_amount, initial_token1_amount) =
        calculate_token_amounts(liquidity, sqrt_v3_lower, sqrt_v3_upper, sqrt_v3_entry);

    // STEP 5: Calculate position at stop loss
    let (token0_amount_at_stop, token1_amount_at_stop) =
        calculate_token_amounts(liquidity, sqrt_v3_lower, sqrt_v3_upper, sqrt_v3_stop);

    // STEP 6: Calculate final base asset amount after stop and swap
    //
    // At stop loss, I'll have a mix of base and shitcoin
    // and need to swap ALL shitcoin back to base
    //
    // Case 1: Base is token0
    //   At stop (upper tick): mostly token0, some token1
    //   Swap token1 (shitcoin) to token0 (base) at stop_price
    //   Final = token0 + (token1 × stop_price)
    //
    // Case 2: Base is token1
    //   At stop (lower tick): mostly token1, some token0
    //   Swap token0 (shitcoin) to token1 (base) at stop_price
    //   Final = (token0 × stop_price) + token1

    let final_base_at_stop = match base_is {
        BaseAsset::Token0 => {
            // Base is token0, shitcoin is token1
            // Swap shitcoin (token1) to base (token0)
            // 1 unit of token1 = stop_price units of token0
            token0_amount_at_stop + (token1_amount_at_stop * stop_price)
        }
        BaseAsset::Token1 => {
            // Shitcoin is token0, base is token1
            // Swap shitcoin (token0) to base (token1)
            // 1 unit of token0 = stop_price units of token1
            token0_amount_at_stop * stop_price + token1_amount_at_stop
        }
    };

    // STEP 7: Calculate stop loss percentage
    let risk_percent =
        ((final_base_at_stop - initial_position_size) / initial_position_size) * 100.0;

    PreTradeAnalysis {
        initial_position_size,
        final_base_at_stop,
        risk_percent,
        liquidity,
        initial_token0_amount,
        initial_token1_amount,
        token0_amount_at_stop,
        token1_amount_at_stop,
        base_is,
        entry_price,
        stop_price,
        upper_price,
    }
}

fn calculate_liquidity_base_is_token0(
    initial_position_size: f64,
    sqrt_v3_entry: f64,
    sqrt_v3_lower: f64,
    sqrt_v3_upper: f64,
) -> f64 {
    let v3_entry = sqrt_v3_entry * sqrt_v3_entry;

    let token0_per_liquidity = (sqrt_v3_upper - sqrt_v3_entry) / (sqrt_v3_upper * sqrt_v3_entry);
    let token1_per_liquidity = sqrt_v3_entry - sqrt_v3_lower;

    // Value in token0 (base) terms
    let value_per_liquidity = token0_per_liquidity + token1_per_liquidity / v3_entry;

    initial_position_size / value_per_liquidity
}

fn calculate_liquidity_base_is_token1(
    initial_base: f64,
    sqrt_v3_entry: f64,
    sqrt_v3_lower: f64,
    sqrt_v3_upper: f64,
) -> f64 {
    let v3_entry = sqrt_v3_entry * sqrt_v3_entry;

    let token0_per_liquidity = (sqrt_v3_upper - sqrt_v3_entry) / (sqrt_v3_upper * sqrt_v3_entry);
    let token1_per_liquidity = sqrt_v3_entry - sqrt_v3_lower;

    // Value in token1 (base) terms
    let value_per_liquidity = token0_per_liquidity * v3_entry + token1_per_liquidity;

    initial_base / value_per_liquidity
}

fn calculate_token_amounts(
    liquidity: f64,
    sqrt_p_lower: f64,
    sqrt_p_upper: f64,
    sqrt_p_current: f64,
) -> (f64, f64) {
    if sqrt_p_current <= sqrt_p_lower {
        let token0 = liquidity * (sqrt_p_upper - sqrt_p_lower) / (sqrt_p_upper * sqrt_p_lower);
        (token0, 0.0)
    } else if sqrt_p_current >= sqrt_p_upper {
        let token1 = liquidity * (sqrt_p_upper - sqrt_p_lower);
        (0.0, token1)
    } else {
        let token0 = liquidity * (sqrt_p_upper - sqrt_p_current) / (sqrt_p_upper * sqrt_p_current);
        let token1 = liquidity * (sqrt_p_current - sqrt_p_lower);
        (token0, token1)
    }
}
