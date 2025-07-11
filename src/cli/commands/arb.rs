use crate::config::base_http_provider;
use crate::protocol::uniswap_v2::{UniV2Pair, get_amount_in, get_amount_out};
use alloy::primitives::utils::format_units;
use alloy::primitives::{Address, U256};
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
        let arb_manager = ArbManager::new().await?;

        match cmd {
            ArbCommands::UniswapV2 {
                token0,
                token1,
                dex_pair,
            } => {
                arb_manager
                    .check_uniswap_v2_arb(token0, token1, dex_pair)
                    .await?
            }
        }

        Ok(())
    }
}

pub struct ArbManager {
    // Add provider for future use when fetching live data
    _provider: Box<dyn alloy::providers::Provider>,
}

impl ArbManager {
    pub async fn new() -> Result<Self> {
        let provider = base_http_provider();
        Ok(Self {
            _provider: Box::new(provider),
        })
    }

    pub async fn check_uniswap_v2_arb(
        &self,
        token0: String,
        token1: String,
        _dex_pair: Option<String>,
    ) -> Result<()> {
        println!("Checking arbitrage opportunity for {}/{}", token0, token1);

        // For now, use the hardcoded example data from Alloy docs
        // TODO: Replace with live data fetching based on token0/token1
        let uniswap_pair = get_hardcoded_uniswap_pair();
        let sushi_pair = get_hardcoded_sushi_pair();

        self.calculate_arbitrage(&uniswap_pair, &sushi_pair).await?;

        Ok(())
    }

    async fn calculate_arbitrage(
        &self,
        uniswap_pair: &UniV2Pair,
        sushi_pair: &UniV2Pair,
    ) -> Result<()> {
        println!("\n=== Arbitrage Calculation ===");
        println!("Uniswap Pair: {}", uniswap_pair.pair_address);
        println!("  - Reserve0: {}", format_units(uniswap_pair.reserve0, 18)?);
        println!("  - Reserve1: {}", format_units(uniswap_pair.reserve1, 18)?);

        println!("Sushi Pair: {}", sushi_pair.pair_address);
        println!("  - Reserve0: {}", format_units(sushi_pair.reserve0, 18)?);
        println!("  - Reserve1: {}", format_units(sushi_pair.reserve1, 18)?);

        let amount_in = get_amount_in(
            uniswap_pair.reserve0,
            uniswap_pair.reserve1,
            false, // is_weth0
            sushi_pair.reserve0,
            sushi_pair.reserve1,
        );

        let dai_amount_out =
            get_amount_out(uniswap_pair.reserve1, uniswap_pair.reserve0, amount_in);

        let weth_amount_out =
            get_amount_out(sushi_pair.reserve0, sushi_pair.reserve1, dai_amount_out);

        println!("\n=== Results ===");
        println!("WETH amount in: {}", format_units(amount_in, 18)?);
        println!("DAI amount out: {}", format_units(dai_amount_out, 18)?);
        println!("WETH amount out: {}", format_units(weth_amount_out, 18)?);

        if weth_amount_out <= amount_in {
            println!("❌ No profit detected");
            return Ok(());
        }

        let profit = weth_amount_out - amount_in;
        println!("✅ Profit detected!");
        println!("WETH profit: {}", format_units(profit, 18)?);

        // Calculate profit percentage
        let profit_basis_points = profit * U256::from(10000) / amount_in;
        let profit_percentage = profit_basis_points.to::<u64>() as f64 / 100.0;
        
        println!("Profit percentage: {:.4}%", profit_percentage);

        Ok(())
    }
}

// Temporary hardcoded data - replace with dynamic fetching later
fn get_hardcoded_uniswap_pair() -> UniV2Pair {
    use alloy::primitives::{address, uint};

    UniV2Pair {
        pair_address: address!("A478c2975Ab1Ea89e8196811F51A7B7Ade33eB11"),
        token0: address!("6B175474E89094C44Da98b954EedeAC495271d0F"), // DAI
        token1: address!("C02aaA39b223FE8D0A0e5C4F27eAD9083C756Cc2"), // WETH
        reserve0: uint!(5757379184482656155651333_U256),
        reserve1: uint!(2163661977684071524779_U256),
    }
}

fn get_hardcoded_sushi_pair() -> UniV2Pair {
    use alloy::primitives::{address, uint};

    UniV2Pair {
        pair_address: address!("C3D03e4F041Fd4cD388c549Ee2A29a9E5075882f"),
        token0: address!("6B175474E89094C44Da98b954EedeAC495271d0F"), // DAI
        token1: address!("C02aaA39b223FE8D0A0e5C4F27eAD9083C756Cc2"), // WETH
        reserve0: uint!(4708372340439455845755380_U256),
        reserve1: uint!(1771680519765574059209_U256),
    }
}
