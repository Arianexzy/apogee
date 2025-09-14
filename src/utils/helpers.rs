use alloy::primitives::{Address, U256};
use eyre::{Result, eyre};

pub fn convert_string_address_to_alloy_address(address: String) -> Result<Address> {
    validate_address(&address)
}

fn validate_address(addr_str: &str) -> Result<Address> {
    addr_str
        .parse::<Address>()
        .map_err(|e| eyre!("Invalid address: {}", e))
}

pub fn deadline() -> U256 {
    U256::from(chrono::Utc::now().timestamp() + 60) // 1min deadline
}
