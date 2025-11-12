use alloy::primitives::{Address, address};

pub const OWNER_ADDRESS: Address = address!("0x83d69deb10dfe66214485ee6445a26a96da5818e");

// Token Addresses
pub const USDC_ADDRESS: Address = address!("0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913");
pub const WETH_ADDRESS: Address = address!("0x4200000000000000000000000000000000000006");
pub const ETH_ADDRESS: Address = address!("0xEeeeeEeeeEeEeeEeEeEeeEEEeeeeEeeeeeeeEEeE"); // Native ETH
pub const STABLE_COINS: &[Address] = &[USDC_ADDRESS, ETH_ADDRESS, WETH_ADDRESS];

// Uniswap V3 Addresses
pub const NONFUNGIBLE_POSITION_MANAGER: Address =
    address!("0x03a520b32C04BF3bEEf7BEb72E919cf822Ed34f1");
