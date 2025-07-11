use alloy::primitives::{Address, address};

// pub const TOKENS: &[(&str, Address)] = &[("WETH", address!("")), ("DAI", address!("0"))];

pub const WETH_ADDRESS: Address = address!("0x4200000000000000000000000000000000000006");
pub const USDC_ADDRESS: Address = address!("0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913");
pub const WETH_USDC_PAIR_ADDRESS: Address = address!("0x88A43bbDF9D098eEC7bCEda4e2494615dfD9bB9C");

pub const TOKEN_PAIRS: &[(Address, Address, Address)] = &[(
    WETH_ADDRESS,
    USDC_ADDRESS,
    address!("0x88A43bbDF9D098eEC7bCEda4e2494615dfD9bB9C"),
)];
