use std::time::Duration;

use alloy::primitives::{Address, U256, aliases::I24};
use eyre::{Result, eyre};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AssetPair {
    pub token0: Address,
    pub token1: Address,
    volatile: Option<Address>,
}

impl AssetPair {
    pub fn classify(
        reference_assets: &[Address],
        token0: Address,
        token1: Address,
    ) -> Result<Self, PairError> {
        match (
            reference_assets.contains(&token0),
            reference_assets.contains(&token1),
        ) {
            (false, false) => Err(PairError::NoReferenceAsset),
            (true, true) => Ok(Self {
                token0,
                token1,
                volatile: None,
            }),
            (true, false) => Ok(Self {
                token0,
                token1,
                volatile: Some(token1),
            }),
            (false, true) => Ok(Self {
                token0,
                token1,
                volatile: Some(token0),
            }),
        }
    }

    #[must_use]
    pub const fn volatile_asset(self) -> Option<Address> {
        self.volatile
    }

    #[must_use]
    pub fn volatile_is_token0(self) -> Option<bool> {
        self.volatile.map(|token| token == self.token0)
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum PairError {
    #[error("position pair contains no configured reference asset")]
    NoReferenceAsset,
}

pub fn deadline_after(duration: Duration) -> Result<U256> {
    let seconds = i64::try_from(duration.as_secs())
        .map_err(|_| eyre!("transaction deadline duration is too large"))?;
    let deadline = chrono::Utc::now()
        .timestamp()
        .checked_add(seconds)
        .ok_or_else(|| eyre!("transaction deadline timestamp overflowed"))?;
    let deadline = u64::try_from(deadline)
        .map_err(|_| eyre!("transaction deadline precedes the Unix epoch"))?;
    Ok(U256::from(deadline))
}

#[must_use]
pub fn determine_stop_loss_tick(volatile_is_token0: bool, tick_lower: I24, tick_upper: I24) -> I24 {
    if volatile_is_token0 {
        tick_lower
    } else {
        tick_upper
    }
}

#[must_use]
pub fn determine_rebalance_tick(volatile_is_token0: bool, tick_lower: I24, tick_upper: I24) -> I24 {
    if volatile_is_token0 {
        tick_upper
    } else {
        tick_lower
    }
}

#[must_use]
pub fn should_trigger_stop_loss(
    volatile_is_token0: bool,
    current_tick: I24,
    stop_loss_tick: I24,
) -> bool {
    if volatile_is_token0 {
        current_tick <= stop_loss_tick
    } else {
        current_tick >= stop_loss_tick
    }
}

#[must_use]
pub fn should_trigger_rebalance(
    volatile_is_token0: bool,
    current_tick: I24,
    rebalance_tick: I24,
) -> bool {
    if volatile_is_token0 {
        current_tick >= rebalance_tick
    } else {
        current_tick <= rebalance_tick
    }
}

#[cfg(test)]
mod tests {
    use alloy::primitives::address;

    use super::*;

    const REFERENCE: Address = address!("0000000000000000000000000000000000000001");
    const VOLATILE: Address = address!("0000000000000000000000000000000000000002");
    const OTHER_REFERENCE: Address = address!("0000000000000000000000000000000000000003");

    #[test]
    fn classifies_pair_direction() {
        let assets = [REFERENCE, OTHER_REFERENCE];
        let pair = AssetPair::classify(&assets, VOLATILE, REFERENCE).expect("valid pair");
        assert_eq!(pair.volatile_asset(), Some(VOLATILE));
        assert_eq!(pair.volatile_is_token0(), Some(true));

        let pair = AssetPair::classify(&assets, REFERENCE, VOLATILE).expect("valid pair");
        assert_eq!(pair.volatile_is_token0(), Some(false));
    }

    #[test]
    fn handles_reference_only_and_unsupported_pairs() {
        let assets = [REFERENCE, OTHER_REFERENCE];
        let pair = AssetPair::classify(&assets, REFERENCE, OTHER_REFERENCE).expect("valid pair");
        assert_eq!(pair.volatile_asset(), None);
        assert_eq!(
            AssetPair::classify(&assets, VOLATILE, Address::ZERO),
            Err(PairError::NoReferenceAsset)
        );
    }

    #[test]
    fn rejects_unrepresentable_transaction_deadlines() {
        assert!(deadline_after(Duration::MAX).is_err());
    }
}
