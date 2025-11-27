use crate::config::APP_CONFIG;
use crate::config::app::{AppConfig, Signer};
use crate::contracts::IERC20;
use crate::rpc_retry;
use alloy::{
    network::Ethereum,
    primitives::{Address, Bytes, U256},
    providers::{DynProvider, Provider, ProviderBuilder},
    rpc::types::TransactionRequest,
};
use eyre::Result;

pub struct Web3 {
    pub app: AppConfig,
    provider: DynProvider<Ethereum>,
    rpc_url: String,
    chain_id: String,
}

impl Web3 {
    pub fn new(rpc_url: String, chain_id: String) -> Result<Self> {
        let url = rpc_url.parse()?;
        let provider = ProviderBuilder::new().connect_http(url);
        let dyn_provider = DynProvider::new(provider);

        Ok(Self {
            app: APP_CONFIG.clone(),
            provider: dyn_provider,
            rpc_url,
            chain_id,
        })
    }

    pub fn chain_id(&self) -> String {
        self.chain_id.clone()
    }

    pub async fn get_web3_params(
        &self,
        wallet_address: Address,
        tx_to_address: Address,
        calldata: Bytes,
    ) -> Result<(u64, u64, u128)> {
        let gas_limit = self
            .estimate_gas(wallet_address, tx_to_address, calldata.clone())
            .await?;

        let nonce = rpc_retry!(self.get_nonce(wallet_address))?;
        let gas_price = rpc_retry!(self.gas_price())?;

        Ok((gas_limit, nonce, gas_price))
    }

    async fn estimate_gas(
        &self,
        wallet_address: Address,
        token_address: Address,
        calldata: Bytes,
    ) -> Result<u64> {
        let tx = TransactionRequest::default()
            .from(wallet_address)
            .to(token_address)
            .input(calldata.into());
        let gas = rpc_retry!(self.provider.estimate_gas(tx.clone()))?;

        // Add a 20% buffer to the gas estimate to prevent complex routing failures
        let gas_buffer = gas * 120 / 100;

        Ok(gas_buffer)
    }

    async fn get_nonce(&self, wallet_address: Address) -> Result<u64> {
        Ok(self.provider.get_transaction_count(wallet_address).await?)
    }

    async fn gas_price(&self) -> Result<u128> {
        Ok(self.provider.get_gas_price().await?)
    }

    pub async fn check_allowance(
        &self,
        token_address: Address,
        wallet_address: Address,
        spender_address: Address,
    ) -> Result<U256> {
        let token_contract = IERC20::new(token_address, &self.provider);
        let allowance = rpc_retry!(
            token_contract
                .allowance(wallet_address, spender_address)
                .call()
        )?;

        Ok(allowance)
    }

    pub fn create_signed_provider(&self, signer: &Signer) -> Result<DynProvider<Ethereum>> {
        let inner = ProviderBuilder::new()
            .wallet(signer.clone())
            .connect_http(self.rpc_url.parse()?);

        Ok(DynProvider::new(inner))
    }

    pub fn build_tx_request(
        &self,
        token_address: Address,
        calldata: Bytes,
        gas_limit: u64,
        nonce: u64,
        gas_price: u128,
    ) -> TransactionRequest {
        TransactionRequest::default()
            .to(token_address)
            .input(calldata.into())
            .value(U256::ZERO)
            .gas_limit(gas_limit)
            .gas_price(gas_price)
            .nonce(nonce)
    }
}
