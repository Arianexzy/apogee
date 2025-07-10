use alloy::primitives::{Address, address};

pub const WETH_ADDRESS: Address = address!("");
pub const DAI_ADDRESS: Address = address!("");

pub const TOKENS: &[(&str, Address)] = &[("WETH", address!("")), ("DAI", address!("0"))];

pub const TOKEN_PAIRS: &[(&str, &str, &str)] = &[
    ("DAI", "WETH", "0xAddressHere"),
    ("WETH", "USDC", "0xAddressHere"),
];
