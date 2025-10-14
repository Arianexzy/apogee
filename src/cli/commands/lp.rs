use crate::dex::base::{position_manager::OpenPositionParams, uniswap_v3_dex::UniV3Controller};
use alloy::primitives::{Address, U256};
use clap::Subcommand;
use eyre::Result;

#[derive(Subcommand)]
pub enum LPCommands {
    CheckPool {
        #[arg(long)]
        pool_address: Address,
    },

    Rebalancer {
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

    UpdateProfitTaker {
      #[arg(long)]
      pool_address: Address,
      #[arg(long)]
      token_id: U256,
      #[arg(long, help = "New profit taker price")]
      price: f64,
    },

    UpdateStopLoss {
      #[arg(long)]
      pool_address: Address,
      #[arg(long)]
      token_id: U256,
      #[arg(long, help = "New stop loss price")]
      price: f64,
    }
}

impl LPCommands {
    pub async fn handle_lp(cmd: LPCommands) -> Result<()> {
        let controller = UniV3Controller::new()?.with_write_provider().await?;

        match cmd {
            LPCommands::CheckPool { pool_address } => {
                controller.check_pool_data(pool_address).await?
            }

            LPCommands::Rebalancer {
                pool_address,
                token_id,
            } => controller.rebalancer_v1(pool_address, token_id).await?,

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

            LPCommands::UpdateProfitTaker { pool_address, token_id, price } => {
              controller.update_profit_taker_tick(pool_address, token_id, price).await?;
            }

            LPCommands::UpdateStopLoss { pool_address, token_id, price } => {
              controller.update_stop_loss_tick(pool_address, token_id, price ).await?;
            }
        };

        Ok(())
    }
}
