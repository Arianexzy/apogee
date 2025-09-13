use crate::config::app::AppConfig;
use crate::config::chains::base::BaseNetwork;
use crate::contracts::IUniswapV3Pool;
use crate::dex::base::position_manager::PositionManager;
use alloy::primitives::aliases::I24;
use alloy::primitives::{Address, U256};
use alloy::providers::Provider;
use eyre::Result;
use op_alloy_network::Optimism;
use std::sync::Arc;

pub struct UniV3Controller<P> {
    network: BaseNetwork,
    app: AppConfig,
    position_manager: Option<PositionManager<P>>,
}

impl UniV3Controller<()> {
    pub fn new() -> Result<Self> {
        Ok(Self {
            network: BaseNetwork::from_env(),
            app: AppConfig::new()?,
            position_manager: None,
        })
    }

    #[must_use]
    pub async fn with_write_provider(self) -> Result<UniV3Controller<impl Provider<Optimism>>> {
        let provider = self.network.write_provider().await?;
        let arc_provider = Arc::new(provider);
        let position_manager = PositionManager::new(Arc::clone(&arc_provider), self.app.clone());

        Ok(UniV3Controller {
            network: self.network,
            app: self.app,
            position_manager: Some(position_manager),
        })
    }
}

impl<P: Provider<Optimism>> UniV3Controller<P> {
    fn pm(&self) -> &PositionManager<P> {
        self.position_manager
            .as_ref()
            .expect("Position manager not initialized")
    }

    async fn get_pool_contract(
        &self,
        pool_address: Address,
    ) -> Result<IUniswapV3Pool::IUniswapV3PoolInstance<impl Provider<Optimism>, Optimism>> {
        let http_provider = self.network.http_provider().await?;
        Ok(IUniswapV3Pool::new(pool_address, http_provider))
    }

    pub async fn check_pool_data(&self, pool_address: Address) -> Result<()> {
        let pool_contract = self.get_pool_contract(pool_address).await?;

        let slot0 = pool_contract.slot0().call().await?;
        let fee = pool_contract.fee().call().await?;
        let liquidity = pool_contract.liquidity().call().await?;

        println!("Current tick: {}", slot0.tick);
        println!("Current sqrtPriceX96: {}", slot0.sqrtPriceX96);
        println!("Current Fee Tier: {}", fee);
        println!("Current Liquidity: {}", liquidity);

        Ok(())
    }

    pub async fn rebalancer(&self, pool_address: Address, token_id: U256) -> Result<()> {
        let pool_contract = self.get_pool_contract(pool_address).await?;

        let (token0, _, tick_lower, tick_upper) = self.pm().get_position(token_id).await?;
        let tick_mid = (tick_lower + tick_upper) / I24::try_from(2)?;

        let mut stop_loss = self
            .pm()
            .determine_stop_loss_tick(token0, tick_lower, tick_upper);
        println!("Position setup - Stop loss at tick: {}", stop_loss);

        loop {
            let slot0 = pool_contract.slot0().call().await?;
            let current_tick = slot0.tick;
            println!("Current Tick: {}", current_tick);

            if self
                .pm()
                .should_trigger_stop_loss(token0, current_tick, stop_loss)
            {
                println!("Stop loss triggered. Closing position...");
                self.pm().close_position(token_id).await?;
                break;
            }

            self.pm().update_trailing_stop_loss(
                token0,
                current_tick,
                &mut stop_loss,
                tick_lower,
                tick_upper,
                tick_mid,
            );

            println!("Sleeping for 5 minutes...");
            tokio::time::sleep(tokio::time::Duration::from_secs(300)).await;
        }

        Ok(())
    }
}
