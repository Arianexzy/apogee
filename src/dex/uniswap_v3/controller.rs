use crate::chains::traits::Chain;
use crate::config::{APP_CONFIG, app::AppConfig};
use crate::dex::uniswap_v3::{
    position_manager::{OpenPositionParams, PositionManager},
    strategies::{
        dynamic::DynamicStrategy, static_active::StaticActiveStrategy,
        static_inactive::StaticInactiveStrategy,
    },
};
use crate::utils::helpers::determine_shitcoin;
use alloy::{
    primitives::{Address, U256},
    providers::Provider,
};
use eyre::Result;
use std::sync::Arc;

pub struct UniV3Controller<C: Chain, P> {
    pub app: AppConfig,
    position_manager: Option<PositionManager<C, P>>,
}

impl<C: Chain> UniV3Controller<C, ()> {
    pub async fn new(chain: C) -> Result<UniV3Controller<C, impl Provider<C::Network>>> {
        let provider = Arc::new(chain.clone().write_provider().await?);
        let pm = PositionManager::new(chain.clone(), provider, APP_CONFIG.clone());

        Ok(UniV3Controller {
            app: APP_CONFIG.clone(),
            position_manager: Some(pm),
        })
    }
}

impl<C, P> UniV3Controller<C, P>
where
    C: Chain,
    P: Provider<C::Network>,
{
    fn pm(&self) -> &PositionManager<C, P> {
        self.position_manager
            .as_ref()
            .expect("Position manager not initialized")
    }

    pub async fn check_pool_data(&self, pool_address: Address) -> Result<()> {
        self.pm().check_pool_data(pool_address).await?;
        Ok(())
    }

    pub async fn open_position(&self, params: OpenPositionParams) -> Result<()> {
        self.pm().open_position(params).await?;
        Ok(())
    }

    pub async fn close_position(&self, token_id: U256) -> Result<()> {
        self.pm().close_position(token_id).await?;
        Ok(())
    }

    pub async fn swap_token_for_usdc(&self, from_token: Address) -> Result<()> {
        self.pm().swap_all_to_usdc_from(from_token).await?;
        Ok(())
    }

    pub async fn swap_tokens(
        &self,
        from_token: Address,
        to_token: Address,
        amount: U256,
    ) -> Result<()> {
        self.pm().swap(from_token, to_token, amount).await?;
        Ok(())
    }

    pub async fn burn_nft(&self, token_id: U256) -> Result<()> {
        self.pm().burn_nft(token_id).await?;
        Ok(())
    }

    pub async fn collect_fees(&self, token_id: U256) -> Result<()> {
        self.pm().collect_fees_and_swap_to_usdc(token_id).await?;
        Ok(())
    }

    pub async fn calculate_fees(&self, token_id: U256) -> Result<()> {
        self.pm().calculate_fees(token_id).await?;
        Ok(())
    }

    pub async fn static_active_rebalancer(
        &self,
        pool_address: Address,
        token_id: U256,
        stop_loss_price: Option<f64>,
        profit_taker_price: Option<f64>,
        max_duration_mins: u64,
    ) -> Result<()> {
        StaticActiveStrategy::execute(
            self.pm(),
            pool_address,
            token_id,
            stop_loss_price,
            profit_taker_price,
            max_duration_mins,
        )
        .await
    }

    pub async fn static_inactive_rebalancer(
        &self,
        pool_address: Address,
        token_id: U256,
        stop_loss_price: Option<f64>,
        profit_taker_price: Option<f64>,
    ) -> Result<()> {
        StaticInactiveStrategy::execute(
            self.pm(),
            pool_address,
            token_id,
            stop_loss_price,
            profit_taker_price,
        )
        .await
    }

    pub async fn dynamic_rebalancer(&self, pool_address: Address, token_id: U256) -> Result<()> {
        DynamicStrategy::execute(self.pm(), self.app.clone(), pool_address, token_id).await
    }
}
