use alloy::primitives::{Address, address};

// Token Addresses
pub const BASE_USDC_ADDRESS: Address = address!("0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913");
pub const BASE_WETH_ADDRESS: Address = address!("0x4200000000000000000000000000000000000006");

// TODO: I think maybe I should change this to the actual Base Eth address. I'm not sure exactly why or where I got this address. Same for Arbitrum below
pub const BASE_ETH_ADDRESS: Address = address!("0xEeeeeEeeeEeEeeEeEeEeeEEEeeeeEeeeeeeeEEeE"); // Native ETH

pub const ARBITRUM_USDC_ADDRESS: Address = address!("0xaf88d065e77c8cC2239327C5EDb3A432268e5831");
pub const ARBITRUM_WETH_ADDRESS: Address = address!("0x82aF49447D8a07e3bd95BD0d56f35241523fBab1");
pub const ARBITRUM_ETH_ADDRESS: Address = address!("0xEeeeeEeeeEeEeeEeEeEeeEEEeeeeEeeeeeeeEEeE"); // Native ETH

pub const POLYGON_USDC_ADDRESS: Address = address!("0x3c499c542cEF5E3811e1192ce70d8cC03d5c3359");
pub const POLYGON_WETH_ADDRESS: Address = address!("0x7ceB23fD6bC0adD59E62ac25578270cFf1b9f619");
pub const POLYGON_ETH_ADDRESS: Address = address!("0xEeeeeEeeeEeEeeEeEeEeeEEEeeeeEeeeeeeeEEeE"); // Native ETH
pub const POLYGON_WPOL_ADDRESS: Address = address!("0x0d500B1d8E8eF31E21C99d1Db9A6444d3ADf1270"); // Native ETH

// Uniswap V3 Addresses
pub const BASE_NONFUNGIBLE_POSITION_MANAGER: Address =
    address!("0x03a520b32C04BF3bEEf7BEb72E919cf822Ed34f1");

pub const ARBITRUM_NONFUNGIBLE_POSITION_MANAGER: Address =
    address!("0xC36442b4a4522E871399CD717aBDD847Ab11FE88");

pub const POLYGON_NONFUNGIBLE_POSITION_MANAGER: Address =
    address!("0xC36442b4a4522E871399CD717aBDD847Ab11FE88");
