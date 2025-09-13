use alloy::primitives::{Address, address};

pub const USDC_ADDRESS: Address = address!("0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913");
pub const WETH_ADDRESS: Address = address!("0x4200000000000000000000000000000000000006");
pub const ETH_ADDRESS: Address = address!("0xEeeeeEeeeEeEeeEeEeEeeEEEeeeeEeeeeeeeEEeE"); // Native ETH
pub const STABLE_COINS: &[Address] = &[USDC_ADDRESS, ETH_ADDRESS, WETH_ADDRESS];

// Uniswap V3 Addresses
pub const ZORA_USDC_POOL_ADDRESS: Address = address!("0x36b4869995672df7e3afc36be795dbb998bc639d");
pub const NONFUNGIBLE_POSITION_MANAGER: Address =
    address!("0x03a520b32C04BF3bEEf7BEb72E919cf822Ed34f1");
