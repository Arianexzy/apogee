use std::sync::Arc;

use alloy::{
    primitives::{Address, U256},
    providers::Provider,
};
use eyre::Result;

use crate::{
    chains::Chain,
    contracts::{IERC20, INonfungiblePositionManager, IUniswapV3Pool},
    dex::uniswap_v3::types::{PoolSnapshot, PositionSnapshot},
    utils::rpc::retry_read,
};

pub(crate) type NfpmInstance<C, P> =
    INonfungiblePositionManager::INonfungiblePositionManagerInstance<Arc<P>, <C as Chain>::Network>;

#[derive(Clone)]
pub struct PositionReader<C: Chain, P> {
    pub chain: C,
    pub provider: Arc<P>,
    pub(crate) nfpm: NfpmInstance<C, P>,
}

impl<C, P> PositionReader<C, P>
where
    C: Chain,
    P: Provider<C::Network>,
{
    pub fn new(chain: C, provider: Arc<P>) -> Self {
        let nfpm = INonfungiblePositionManager::new(chain.metadata().nfpm, Arc::clone(&provider));
        Self {
            chain,
            provider,
            nfpm,
        }
    }

    pub fn pool_contract(
        &self,
        address: Address,
    ) -> IUniswapV3Pool::IUniswapV3PoolInstance<Arc<P>, C::Network> {
        IUniswapV3Pool::new(address, Arc::clone(&self.provider))
    }

    pub async fn position(&self, token_id: U256) -> Result<PositionSnapshot> {
        let position = retry_read(|| async { self.nfpm.positions(token_id).call().await }).await?;
        Ok(PositionSnapshot {
            token_id,
            token0: position.token0,
            token1: position.token1,
            fee: position.fee,
            tick_lower: position.tickLower,
            tick_upper: position.tickUpper,
            liquidity: position.liquidity,
        })
    }

    pub async fn pool(&self, address: Address) -> Result<PoolSnapshot> {
        let pool = self.pool_contract(address);
        let token0_call = pool.token0();
        let token1_call = pool.token1();
        let slot0_call = pool.slot0();
        let fee_call = pool.fee();
        let liquidity_call = pool.liquidity();
        let tick_spacing_call = pool.tickSpacing();
        let (token0, token1, slot0, fee, liquidity, tick_spacing) = tokio::try_join!(
            retry_read(|| async { token0_call.call().await }),
            retry_read(|| async { token1_call.call().await }),
            retry_read(|| async { slot0_call.call().await }),
            retry_read(|| async { fee_call.call().await }),
            retry_read(|| async { liquidity_call.call().await }),
            retry_read(|| async { tick_spacing_call.call().await }),
        )?;
        Ok(PoolSnapshot {
            address,
            token0,
            token1,
            tick: slot0.tick,
            sqrt_price_x96: slot0.sqrtPriceX96,
            fee,
            liquidity,
            tick_spacing,
        })
    }

    pub async fn decimals(&self, token: Address) -> Result<u8> {
        let contract = IERC20::new(token, Arc::clone(&self.provider));
        Ok(retry_read(|| async { contract.decimals().call().await }).await?)
    }

    pub async fn balance(&self, token: Address, owner: Address) -> Result<U256> {
        if token == self.chain.metadata().native_token {
            return Ok(retry_read(|| async { self.provider.get_balance(owner).await }).await?);
        }
        let contract = IERC20::new(token, Arc::clone(&self.provider));
        Ok(retry_read(|| async { contract.balanceOf(owner).call().await }).await?)
    }
}
