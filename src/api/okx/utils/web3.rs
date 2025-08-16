use crate::utils::signer::Signer;
use alloy::rpc::types::TransactionRequest;
use alloy::sol;
use alloy::{
    network::Ethereum,
    primitives::{Address, Bytes, U256},
    providers::{DynProvider, Provider, ProviderBuilder},
};
use eyre::Result;

sol! {
  #[sol(rpc)]
  interface IERC20 {
    function allowance(address owner, address spender) external view returns (uint256);
  }
}

pub struct Web3Utils {
    provider: DynProvider<Ethereum>,
    rpc_url: String,
    chain_id: String,
}

impl Web3Utils {
    pub fn new(rpc_url: String, chain_id: String) -> Result<Self> {
        let url = rpc_url.parse()?;
        let provider = ProviderBuilder::new().connect_http(url);
        let dyn_provider = DynProvider::new(provider);

        Ok(Self {
            provider: dyn_provider,
            rpc_url,
            chain_id,
        })
    }

    pub fn rpc_url(&self) -> &str {
        &self.rpc_url
    }

    pub fn chain_id(&self) -> String {
        self.chain_id.clone()
    }

    pub fn get_signer(&self) -> Signer {
        Signer::new()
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

        let nonce = self.get_nonce(wallet_address).await?;
        let gas_price = self.gas_price().await?;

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
        let gas = self.provider.estimate_gas(tx).await?;

        Ok(gas)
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
        let allowance = token_contract
            .allowance(wallet_address, spender_address)
            .call()
            .await?;

        Ok(allowance)
    }


    pub fn create_signed_provider(&self, signer: Signer) -> Result<DynProvider<Ethereum>> {
      let inner = ProviderBuilder::new()
            .wallet(signer.signing_key)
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
