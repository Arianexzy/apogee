use alloy::primitives::{U256, aliases::I24};
use eyre::Result;

/// Convert a human-readable price into a valid Uniswap v3 tick
pub fn price_to_tick(
    price: f64,
    decimals_token0: u8,
    decimals_token1: u8,
    tick_spacing: I24,
) -> Result<I24> {
    // Adjust for decimals: pool "price" is in raw smallest units
    let exp = (decimals_token1 as i32 - decimals_token0 as i32) as f64;
    let price_raw = price * 10f64.powf(exp);

    // Convert raw price -> tick (as i32 first)
    let tick: i32 = (price_raw.ln() / 1.0001f64.ln()).floor() as i32;
    let tick_spacing_i32: i32 = tick_spacing.try_into()?;

    // Snap tick to nearest valid multiple of tick_spacing
    let snapped = (tick / tick_spacing_i32) * tick_spacing_i32;

    Ok(I24::try_from(snapped)?)
}

pub fn tick_to_price(tick: I24, decimals_token0: u8, decimals_token1: u8) -> Result<f64> {
    let tick_i32: i32 = tick.try_into()?;
    let price_raw = 1.0001_f64.powi(tick_i32);
    
    // Reverse the decimal adjustment to get human-readable price
    let exp = (decimals_token0 as i32 - decimals_token1 as i32) as f64;
    let price = price_raw * 10f64.powf(exp);
    Ok(price)
}
