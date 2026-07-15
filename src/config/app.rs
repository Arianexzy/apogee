use std::{env, path::PathBuf, str::FromStr};

use alloy::{
    primitives::{Address, U256},
    signers::local::PrivateKeySigner,
};
use eyre::{Context, Result};
use thiserror::Error;

pub type Signer = PrivateKeySigner;

const DEFAULT_KEYSTORE_NAME: &str = "apogee";
const DEFAULT_SLIPPAGE_BPS: u16 = 50;
const MAX_SLIPPAGE_BPS: u16 = 500;

/// Decrypted wallet material required only by commands that sign transactions.
#[derive(Clone)]
pub struct WalletConfig {
    pub address: Address,
    pub signer: Signer,
}

impl WalletConfig {
    pub fn from_env() -> Result<Self> {
        let password = required_env("APOGEE_KEYSTORE_PASSWORD")?;
        let name =
            env::var("APOGEE_KEYSTORE_NAME").unwrap_or_else(|_| DEFAULT_KEYSTORE_NAME.to_string());
        validate_keystore_name(&name)?;

        let path = PathBuf::from("keystore").join(format!("{name}.json"));
        let signer = Signer::decrypt_keystore(&path, password)
            .wrap_err_with(|| format!("failed to decrypt keystore {}", path.display()))?;
        let address = signer.address();

        if let Ok(expected) = env::var("APOGEE_WALLET_ADDRESS")
            && !expected.trim().is_empty()
        {
            let expected = expected
                .parse::<Address>()
                .wrap_err("APOGEE_WALLET_ADDRESS is not a valid EVM address")?;
            if expected != address {
                eyre::bail!(
                    "keystore address {address} does not match APOGEE_WALLET_ADDRESS {expected}"
                );
            }
        }

        Ok(Self { address, signer })
    }
}

/// A validated percentage represented exactly in basis points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlippageBps(u16);

impl SlippageBps {
    pub fn from_env() -> Result<Self> {
        match env::var("APOGEE_SLIPPAGE_PERCENT") {
            Ok(value) => value.parse().map_err(Into::into),
            Err(env::VarError::NotPresent) => Ok(Self(DEFAULT_SLIPPAGE_BPS)),
            Err(error) => Err(error.into()),
        }
    }

    #[must_use]
    pub const fn basis_points(self) -> u16 {
        self.0
    }

    #[must_use]
    pub fn as_percent_string(self) -> String {
        let whole = self.0 / 100;
        match self.0 % 100 {
            0 => whole.to_string(),
            fraction if fraction % 10 == 0 => format!("{whole}.{}", fraction / 10),
            fraction => format!("{whole}.{fraction:02}"),
        }
    }

    #[must_use]
    pub fn minimum_amount(self, amount: U256) -> U256 {
        amount * U256::from(10_000 - self.0) / U256::from(10_000)
    }
}

impl Default for SlippageBps {
    fn default() -> Self {
        Self(DEFAULT_SLIPPAGE_BPS)
    }
}

impl FromStr for SlippageBps {
    type Err = SlippageError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let value = value.trim();
        let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
        if whole.is_empty()
            || !whole.bytes().all(|byte| byte.is_ascii_digit())
            || fraction.len() > 2
            || !fraction.bytes().all(|byte| byte.is_ascii_digit())
        {
            return Err(SlippageError::Invalid(value.to_string()));
        }

        let whole = whole
            .parse::<u16>()
            .map_err(|_| SlippageError::OutOfRange)?;
        let fraction = match fraction.len() {
            0 => 0,
            1 => {
                fraction
                    .parse::<u16>()
                    .map_err(|_| SlippageError::OutOfRange)?
                    * 10
            }
            2 => fraction
                .parse::<u16>()
                .map_err(|_| SlippageError::OutOfRange)?,
            _ => return Err(SlippageError::Invalid(value.to_string())),
        };
        let basis_points = whole
            .checked_mul(100)
            .and_then(|basis_points| basis_points.checked_add(fraction))
            .ok_or(SlippageError::OutOfRange)?;
        if !(1..=MAX_SLIPPAGE_BPS).contains(&basis_points) {
            return Err(SlippageError::OutOfRange);
        }

        Ok(Self(basis_points))
    }
}

#[derive(Debug, Error)]
pub enum SlippageError {
    #[error("invalid slippage percentage: {0}")]
    Invalid(String),
    #[error("slippage must be between 0.01% and 5% with at most two decimal places")]
    OutOfRange,
}

pub fn validate_keystore_name(name: &str) -> Result<()> {
    if name.is_empty()
        || !name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
    {
        eyre::bail!("keystore name may contain only ASCII letters, digits, '-' and '_'");
    }
    Ok(())
}

fn required_env(name: &str) -> Result<String> {
    let value = env::var(name).wrap_err_with(|| format!("{name} is not set"))?;
    if value.is_empty() {
        eyre::bail!("{name} is empty");
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_formats_slippage() {
        let slippage: SlippageBps = "0.5".parse().expect("valid slippage");
        assert_eq!(slippage.basis_points(), 50);
        assert_eq!(slippage.as_percent_string(), "0.5");
        assert_eq!(
            slippage.minimum_amount(U256::from(10_000)),
            U256::from(9_950)
        );

        let slippage: SlippageBps = "0.29".parse().expect("exact decimal slippage");
        assert_eq!(slippage.basis_points(), 29);
        assert_eq!(slippage.as_percent_string(), "0.29");
    }

    #[test]
    fn rejects_unsafe_or_imprecise_slippage() {
        assert!("0".parse::<SlippageBps>().is_err());
        assert!("5.01".parse::<SlippageBps>().is_err());
        assert!("0.005".parse::<SlippageBps>().is_err());
    }

    #[test]
    fn rejects_path_like_keystore_names() {
        assert!(validate_keystore_name("../wallet").is_err());
        assert!(validate_keystore_name("wallet/main").is_err());
        assert!(validate_keystore_name("wallet_01").is_ok());
    }
}
