use crate::chains::Chain;
use crate::chains::bnb::BnbNetwork;
use crate::chains::{
    SupportedChain, arbitrum::ArbitrumNetwork, base::BaseNetwork, polygon::PolygonNetwork,
};
use crate::dex::uniswap_v3::{controller::UniV3Controller, position_manager::OpenPositionParams};
use crate::utils::calculate_risk::*;
use alloy::primitives::{Address, U256};
use alloy::providers::Provider;
use clap::Subcommand;
use eyre::Result;

#[derive(Subcommand)]
pub enum LPCommands {
    CheckPool {
        #[arg(long)]
        pool_address: Address,
    },

    StaticActiveRebalancer {
        #[arg(long)]
        token_id: U256,
        #[arg(long)]
        pool_address: Address,
        #[arg(long, help = "Optional custom stop loss price (human-readable)")]
        stop_loss_price: Option<f64>,
        #[arg(long, help = "Optional custom profit taker price (human-readable)")]
        profit_taker_price: Option<f64>,
        #[arg(
            long,
            help = "Max duration LP should last in mins. This should be as long as it can as there is another variable in the code that adjusts stops based on half this time"
        )]
        max_duration_mins: u64,
    },

    StaticInactiveRebalancer {
        #[arg(long)]
        token_id: U256,
        #[arg(long)]
        pool_address: Address,
        #[arg(long, help = "Optional custom stop loss price (human-readable)")]
        stop_loss_price: Option<f64>,
        #[arg(long, help = "Optional custom profit taker price (human-readable)")]
        profit_taker_price: Option<f64>,
    },

    DynamicRebalancer {
        #[arg(long)]
        token_id: U256,
        #[arg(long)]
        pool_address: Address,
    },

    ClosePosition {
        #[arg(long)]
        token_id: U256,
    },

    SwapAllForUSDC {
        #[arg(long, help = "This will swap all of the given token for USDC")]
        from_token: Address,
    },

    Swap {
        #[arg(long)]
        from_token: Address,
        #[arg(long)]
        to_token: Address,
        #[arg(long)]
        amount: U256,
    },

    BurnNft {
        #[arg(long)]
        token_id: U256,
    },

    CollectFees {
        #[arg(long)]
        token_id: U256,
    },

    OpenPosition {
        #[arg(long, help = "First token address")]
        token0: Address,
        #[arg(long, help = "Second token address")]
        token1: Address,
        #[arg(long, help = "Uniswap V3 pool contract address")]
        pool_address: Address,
        #[arg(
            long,
            help = "Lower price boundary that will be converted to the lower tick"
        )]
        price_lower: f64,
        #[arg(
            long,
            help = "Upper price boundary that will be converted to the upper tick"
        )]
        price_upper: f64,
        #[arg(long, help = "Desired amount of token0 (human-readable, e.g. 1.5)")]
        amount0_desired: String,
        #[arg(long, help = "Desired amount of token1 (human-readable, e.g. 1500.0)")]
        amount1_desired: String,
        #[arg(
            long,
            help = "Minimum amount of token0 (optional)",
            default_value = "0"
        )]
        amount0_min: U256,
        #[arg(
            long,
            help = "Minimum amount of token1 (optional)",
            default_value = "0"
        )]
        amount1_min: U256,
    },

    CalculateRisk {
        #[arg(long)]
        initial_size: f64,
        #[arg(long)]
        entry_price: f64,
        #[arg(long)]
        stop_price: f64,
        #[arg(long)]
        upper_price: f64,
        #[arg(long)]
        base_is_token0: bool,
    },

    CalculateFees {
        #[arg(long)]
        token_id: U256,
    },
}

impl LPCommands {
    pub async fn handle_lp(cmd: LPCommands, chain_str: String) -> Result<()> {
        let chain = SupportedChain::from_str(&chain_str)?;

        match chain {
            SupportedChain::Arbitrum(chain_config) => {
                let controller = UniV3Controller::<ArbitrumNetwork, ()>::new(chain_config).await?;
                Self::execute_command(controller, cmd).await
            }
            SupportedChain::Base(chain_config) => {
                let controller = UniV3Controller::<BaseNetwork, ()>::new(chain_config).await?;
                Self::execute_command(controller, cmd).await
            }
            SupportedChain::Bnb(chain_config) => {
                let controller = UniV3Controller::<BnbNetwork, ()>::new(chain_config).await?;
                Self::execute_command(controller, cmd).await
            }
            SupportedChain::Polygon(chain_config) => {
                let controller = UniV3Controller::<PolygonNetwork, ()>::new(chain_config).await?;
                Self::execute_command(controller, cmd).await
            }
        }
    }

    async fn execute_command<C, P>(controller: UniV3Controller<C, P>, cmd: LPCommands) -> Result<()>
    where
        C: Chain,
        P: Provider<C::Network>,
    {
        match cmd {
            LPCommands::CheckPool { pool_address } => {
                controller.check_pool_data(pool_address).await?
            }

            LPCommands::StaticActiveRebalancer {
                pool_address,
                token_id,
                stop_loss_price,
                profit_taker_price,
                max_duration_mins,
            } => {
                controller
                    .static_active_rebalancer(
                        pool_address,
                        token_id,
                        stop_loss_price,
                        profit_taker_price,
                        max_duration_mins,
                    )
                    .await?
            }

            LPCommands::StaticInactiveRebalancer {
                pool_address,
                token_id,
                stop_loss_price,
                profit_taker_price,
            } => {
                controller
                    .static_inactive_rebalancer(
                        pool_address,
                        token_id,
                        stop_loss_price,
                        profit_taker_price,
                    )
                    .await?
            }

            LPCommands::DynamicRebalancer {
                token_id,
                pool_address,
            } => {
                controller
                    .dynamic_rebalancer(pool_address, token_id)
                    .await?
            }

            LPCommands::ClosePosition { token_id } => {
                controller.close_position(token_id).await?;
            }

            LPCommands::SwapAllForUSDC { from_token } => {
                controller.swap_token_for_usdc(from_token).await?;
            }

            LPCommands::Swap {
                from_token,
                to_token,
                amount,
            } => {
                controller.swap_tokens(from_token, to_token, amount).await?;
            }

            LPCommands::BurnNft { token_id } => {
                controller.burn_nft(token_id).await?;
            }

            LPCommands::CollectFees { token_id } => {
                controller.collect_fees(token_id).await?;
            }

            LPCommands::OpenPosition {
                token0,
                token1,
                pool_address,
                price_lower,
                price_upper,
                amount0_desired,
                amount1_desired,
                amount0_min,
                amount1_min,
            } => {
                let params = OpenPositionParams {
                    token0,
                    token1,
                    pool_address,
                    price_lower,
                    price_upper,
                    amount0_desired,
                    amount1_desired,
                    amount0_min,
                    amount1_min,
                };
                controller.open_position(params).await?;
            }

            LPCommands::CalculateRisk {
                initial_size,
                entry_price,
                stop_price,
                upper_price,
                base_is_token0,
            } => {
                let analysis = calculate_risk(
                    initial_size,
                    entry_price,
                    stop_price,
                    upper_price,
                    base_is_token0,
                );
                println!("Final Amount: ${:.2}", analysis.final_base_at_stop);
                println!(
                    "Total Loss: ${:.2}",
                    initial_size - analysis.final_base_at_stop
                );
                println!("Risk Percent: {:.2}%", analysis.risk_percent);
            }

            LPCommands::CalculateFees { token_id } => {
                controller.calculate_fees(token_id).await?;
            }
        };

        Ok(())
    }
}
