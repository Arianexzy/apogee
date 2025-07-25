use crate::chains::base::dex;
use crate::config::base_http_provider;
use clap::Subcommand;
use eyre::Result;

#[derive(Subcommand)]
pub enum ArbCommands {
    /// Check UniswapV2 arbitrage opportunities between two DEXs
    UniswapV2 {
        /// First token address
        token0: String,
        /// Second token address
        token1: String,
        /// Optional: specify DEX pair (default: uniswap vs sushiswap)
        #[arg(long)]
        dex_pair: Option<String>,
    },
}

impl ArbCommands {
    pub async fn handle_arb(cmd: ArbCommands) -> Result<()> {
        let arb_service = ArbService::new().await?;

        match cmd {
            ArbCommands::UniswapV2 {
                token0,
                token1,
                dex_pair,
            } => {
                arb_service
                    .check_uniswap_v2_arb(token0, token1, dex_pair)
                    .await?
            }
        }

        Ok(())
    }
}

pub struct ArbService {
    // Add provider for future use when fetching live data
    _provider: Box<dyn alloy::providers::Provider>,
}

impl ArbService {
    pub async fn new() -> Result<Self> {
        let provider = base_http_provider();
        Ok(Self {
            _provider: Box::new(provider?),
        })
    }

    pub async fn check_uniswap_v2_arb(
        &self,
        token0: String,
        token1: String,
        _dex_pair: Option<String>,
    ) -> Result<()> {
        println!("Checking arbitrage opportunity for {}/{}", token0, token1);
        dex::uniswap_v2::arb_test().await?;
        Ok(())
    }
}
