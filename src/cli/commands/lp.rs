use crate::dex::base::uniswap_v3_dex::UniV3Controller;
use crate::utils::tick_math::price_to_tick;
use crate::{contracts::INonfungiblePositionManager::MintParams, utils::helpers::deadline};
use alloy::primitives::{Address, U256, utils::parse_units};
use clap::Subcommand;
use eyre::{Result, bail};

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
    SwapToken {
        #[arg(long)]
        from_token: Address,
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
        #[arg(long, help = "Uniswap V3 pool contract address")]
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
            } => controller.rebalancer(pool_address, token_id).await?,

            LPCommands::ClosePosition { token_id } => {
                controller.close_position(token_id).await?;
            }

            LPCommands::SwapToken { from_token } => {
                controller.swap_token(from_token).await?;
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
                let wallet = controller.app.wallet_address;
                let deadline = deadline();
                let decimals_token0 = controller.get_decimals(token0).await?;
                let decimals_token1 = controller.get_decimals(token1).await?;

                let raw_amount0_desired = parse_units(&amount0_desired, decimals_token0)?.into();
                let raw_amount1_desired = parse_units(&amount1_desired, decimals_token1)?.into();

                let pool_contract = controller.get_pool_contract(pool_address).await?;
                let tick_spacing = pool_contract.tickSpacing().call().await?;
                let fee = pool_contract.fee().call().await?;

                let tick_lower =
                    price_to_tick(price_lower, decimals_token0, decimals_token1, tick_spacing)?;
                let tick_upper =
                    price_to_tick(price_upper, decimals_token0, decimals_token1, tick_spacing)?;

                if tick_lower >= tick_upper {
                    bail!("Invalid range: tick_lower must be < tick_upper");
                }
                let params = MintParams {
                    token0,
                    token1,
                    fee,
                    tickLower: tick_lower,
                    tickUpper: tick_upper,
                    amount0Desired: raw_amount0_desired,
                    amount1Desired: raw_amount1_desired,
                    amount0Min: amount0_min,
                    amount1Min: amount1_min,
                    recipient: wallet,
                    deadline: deadline,
                };

                println!("Opening position with params:");
                println!("  Token0: {}", token0);
                println!("  Token1: {}", token1);
                println!("  Fee: {}", fee);
                println!("  Tick Range: {} to {}", tick_lower, tick_upper);
                println!("  Amount0 Desired: {}", raw_amount0_desired);
                println!("  Amount1 Desired: {}", raw_amount1_desired);
                println!("  Recipient: {}", wallet);

                controller.open_position(params).await?;
            }
        };

        Ok(())
    }
}
