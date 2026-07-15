use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaseAsset {
    Token0,
    Token1,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PreTradeAnalysis {
    pub initial_position_size: f64,
    pub final_base_at_stop: f64,
    pub risk_percent: f64,
    pub liquidity: f64,
    pub initial_token0_amount: f64,
    pub initial_token1_amount: f64,
    pub token0_amount_at_stop: f64,
    pub token1_amount_at_stop: f64,
    pub base_is: BaseAsset,
    pub entry_price: f64,
    pub stop_price: f64,
    pub upper_price: f64,
}

pub fn calculate_risk(
    initial_position_size: f64,
    entry_price: f64,
    stop_price: f64,
    upper_price: f64,
    base_is_token0: bool,
) -> Result<PreTradeAnalysis, RiskError> {
    validate_inputs(initial_position_size, entry_price, stop_price, upper_price)?;

    let base_is = if base_is_token0 {
        BaseAsset::Token0
    } else {
        BaseAsset::Token1
    };
    Ok(risk_calculator(
        initial_position_size,
        entry_price,
        stop_price,
        upper_price,
        base_is,
    ))
}

#[derive(Debug, Error, PartialEq)]
pub enum RiskError {
    #[error("{field} must be finite and greater than zero")]
    InvalidNumber { field: &'static str },
    #[error("prices must satisfy stop_price < entry_price < upper_price")]
    InvalidPriceOrder,
}

fn validate_inputs(
    initial_position_size: f64,
    entry_price: f64,
    stop_price: f64,
    upper_price: f64,
) -> Result<(), RiskError> {
    for (field, value) in [
        ("initial_position_size", initial_position_size),
        ("entry_price", entry_price),
        ("stop_price", stop_price),
        ("upper_price", upper_price),
    ] {
        if !value.is_finite() || value <= 0.0 {
            return Err(RiskError::InvalidNumber { field });
        }
    }

    if !(stop_price < entry_price && entry_price < upper_price) {
        return Err(RiskError::InvalidPriceOrder);
    }
    Ok(())
}

fn risk_calculator(
    initial_position_size: f64,
    entry_price: f64,
    stop_price: f64,
    upper_price: f64,
    base_is: BaseAsset,
) -> PreTradeAnalysis {
    let (v3_entry, v3_stop, v3_lower, v3_upper) = match base_is {
        BaseAsset::Token0 => {
            let entry = 1.0 / entry_price;
            let lower = 1.0 / upper_price;
            let upper = 1.0 / stop_price;
            (entry, upper, lower, upper)
        }
        BaseAsset::Token1 => (entry_price, stop_price, stop_price, upper_price),
    };

    let sqrt_entry = v3_entry.sqrt();
    let sqrt_lower = v3_lower.sqrt();
    let sqrt_upper = v3_upper.sqrt();
    let sqrt_stop = v3_stop.sqrt();

    let liquidity = match base_is {
        BaseAsset::Token0 => calculate_liquidity_base_is_token0(
            initial_position_size,
            sqrt_entry,
            sqrt_lower,
            sqrt_upper,
        ),
        BaseAsset::Token1 => calculate_liquidity_base_is_token1(
            initial_position_size,
            sqrt_entry,
            sqrt_lower,
            sqrt_upper,
        ),
    };

    let (initial_token0_amount, initial_token1_amount) =
        calculate_token_amounts(liquidity, sqrt_lower, sqrt_upper, sqrt_entry);
    let (token0_amount_at_stop, token1_amount_at_stop) =
        calculate_token_amounts(liquidity, sqrt_lower, sqrt_upper, sqrt_stop);

    let final_base_at_stop = match base_is {
        BaseAsset::Token0 => token0_amount_at_stop + token1_amount_at_stop * stop_price,
        BaseAsset::Token1 => token0_amount_at_stop * stop_price + token1_amount_at_stop,
    };
    let risk_percent =
        ((initial_position_size - final_base_at_stop) / initial_position_size) * 100.0;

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
    initial_base: f64,
    sqrt_entry: f64,
    sqrt_lower: f64,
    sqrt_upper: f64,
) -> f64 {
    let entry = sqrt_entry * sqrt_entry;
    let token0_per_liquidity = (sqrt_upper - sqrt_entry) / (sqrt_upper * sqrt_entry);
    let token1_per_liquidity = sqrt_entry - sqrt_lower;
    initial_base / (token0_per_liquidity + token1_per_liquidity / entry)
}

fn calculate_liquidity_base_is_token1(
    initial_base: f64,
    sqrt_entry: f64,
    sqrt_lower: f64,
    sqrt_upper: f64,
) -> f64 {
    let entry = sqrt_entry * sqrt_entry;
    let token0_per_liquidity = (sqrt_upper - sqrt_entry) / (sqrt_upper * sqrt_entry);
    let token1_per_liquidity = sqrt_entry - sqrt_lower;
    initial_base / (token0_per_liquidity * entry + token1_per_liquidity)
}

fn calculate_token_amounts(
    liquidity: f64,
    sqrt_lower: f64,
    sqrt_upper: f64,
    sqrt_current: f64,
) -> (f64, f64) {
    if sqrt_current <= sqrt_lower {
        (
            liquidity * (sqrt_upper - sqrt_lower) / (sqrt_upper * sqrt_lower),
            0.0,
        )
    } else if sqrt_current >= sqrt_upper {
        (0.0, liquidity * (sqrt_upper - sqrt_lower))
    } else {
        (
            liquidity * (sqrt_upper - sqrt_current) / (sqrt_upper * sqrt_current),
            liquidity * (sqrt_current - sqrt_lower),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_positive_loss_for_both_token_orders() {
        for base_is_token0 in [true, false] {
            let result =
                calculate_risk(100.0, 0.05, 0.03, 0.07, base_is_token0).expect("valid input");
            assert!(result.final_base_at_stop < result.initial_position_size);
            assert!(result.risk_percent > 0.0);
        }
    }

    #[test]
    fn rejects_invalid_numbers_and_price_order() {
        assert!(calculate_risk(0.0, 0.05, 0.03, 0.07, false).is_err());
        assert!(calculate_risk(100.0, 0.03, 0.05, 0.07, false).is_err());
        assert!(calculate_risk(100.0, f64::NAN, 0.03, 0.07, false).is_err());
    }
}
