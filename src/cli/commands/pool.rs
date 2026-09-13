use std::sync::Arc;

use alloy::primitives::Address;
use clap::Subcommand;
use eyre::Result;

use crate::{
    chains::{Chain, SupportedChain, validate_provider_chain},
    cli::commands::common::ChainArgs,
    dex::uniswap_v3::{reader::PositionReader, types::PoolSnapshot},
};

#[derive(Debug, Subcommand)]
pub enum PoolCommands {
    /// Read current pool state without loading a wallet.
    Inspect {
        #[command(flatten)]
        network: ChainArgs,
        #[arg(long)]
        pool_address: Address,
    },
}

impl PoolCommands {
    pub async fn handle(self) -> Result<()> {
        let (chain_name, pool_address) = match self {
            Self::Inspect {
                network,
                pool_address,
            } => (network.chain, pool_address),
        };
        match SupportedChain::from_name(chain_name)? {
            SupportedChain::Arbitrum(chain) => inspect_pool(chain, pool_address).await,
            SupportedChain::Base(chain) => inspect_pool(chain, pool_address).await,
            SupportedChain::Bnb(chain) => inspect_pool(chain, pool_address).await,
            SupportedChain::Ethereum(chain) => inspect_pool(chain, pool_address).await,
            SupportedChain::Polygon(chain) => inspect_pool(chain, pool_address).await,
        }
    }
}

async fn inspect_pool<C: Chain>(chain: C, address: Address) -> Result<()> {
    let provider = Arc::new(chain.clone().http_provider());
    validate_provider_chain(&chain, &*provider).await?;
    let pool = PositionReader::new(chain, provider).pool(address).await?;
    print_pool(pool);
    Ok(())
}

fn print_pool(pool: PoolSnapshot) {
    println!("Pool: {}", pool.address);
    println!("Token0: {}", pool.token0);
    println!("Token1: {}", pool.token1);
    println!("Tick: {}", pool.tick);
    println!("sqrtPriceX96: {}", pool.sqrt_price_x96);
    println!("Fee tier: {}", pool.fee);
    println!("Liquidity: {}", pool.liquidity);
    println!("Tick spacing: {}", pool.tick_spacing);
}
