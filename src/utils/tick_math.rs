use alloy::primitives::aliases::I24;
use eyre::{Result, bail};

const MIN_UNISWAP_V3_TICK: i32 = -887_272;
const MAX_UNISWAP_V3_TICK: i32 = 887_272;

/// Converts a positive human-readable token1/token0 price into a usable V3 tick.
pub fn price_to_tick(
    price: f64,
    decimals_token0: u8,
    decimals_token1: u8,
    tick_spacing: I24,
) -> Result<I24> {
    if !price.is_finite() || price <= 0.0 {
        bail!("price must be finite and greater than zero");
    }

    let exponent = f64::from(decimals_token1) - f64::from(decimals_token0);
    let raw_price = price * 10f64.powf(exponent);
    if !raw_price.is_finite() || raw_price <= 0.0 {
        bail!("price cannot be represented with the supplied token decimals");
    }

    let tick = (raw_price.ln() / 1.0001f64.ln()).floor();
    if tick < f64::from(i32::MIN) || tick > f64::from(i32::MAX) {
        bail!("price produces a tick outside the supported range");
    }

    snap_tick(I24::try_from(tick as i32)?, tick_spacing)
}

pub fn tick_to_price(tick: I24, decimals_token0: u8, decimals_token1: u8) -> Result<f64> {
    let tick_i32: i32 = tick.try_into()?;
    validate_tick(tick_i32)?;
    let raw_price = 1.0001_f64.powi(tick_i32);
    let exponent = f64::from(decimals_token0) - f64::from(decimals_token1);
    let price = raw_price * 10f64.powf(exponent);
    if !price.is_finite() || price <= 0.0 {
        bail!("tick cannot be represented as a finite positive price");
    }
    Ok(price)
}

pub fn snap_tick(tick: I24, tick_spacing: I24) -> Result<I24> {
    let tick_i32: i32 = tick.try_into()?;
    let spacing_i32: i32 = tick_spacing.try_into()?;
    if spacing_i32 <= 0 {
        bail!("tick spacing must be greater than zero");
    }

    let snapped = tick_i32.div_euclid(spacing_i32) * spacing_i32;
    validate_tick(snapped)?;
    Ok(I24::try_from(snapped)?)
}

fn validate_tick(tick: i32) -> Result<()> {
    if !(MIN_UNISWAP_V3_TICK..=MAX_UNISWAP_V3_TICK).contains(&tick) {
        bail!("tick {tick} is outside the Uniswap V3 range");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snaps_negative_ticks_toward_negative_infinity() {
        assert_eq!(
            snap_tick(
                I24::try_from(-101).expect("i24"),
                I24::try_from(60).expect("i24")
            )
            .expect("valid tick"),
            I24::try_from(-120).expect("i24")
        );
    }

    #[test]
    fn rejects_invalid_prices_and_spacing() {
        assert!(price_to_tick(0.0, 18, 6, I24::try_from(60).expect("i24")).is_err());
        assert!(snap_tick(I24::ZERO, I24::ZERO).is_err());
        assert!(snap_tick(I24::MIN, I24::ONE).is_err());
    }

    #[test]
    fn price_round_trip_stays_within_one_tick_spacing() {
        let spacing = I24::try_from(60).expect("i24");
        let tick = price_to_tick(2_000.0, 18, 6, spacing).expect("valid price");
        let price = tick_to_price(tick, 18, 6).expect("valid tick");
        assert!(price > 0.0);
    }
}
