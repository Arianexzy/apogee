use crate::api::okx::{
    approval::ApprovalManager,
    swap::{SwapManager, SwapTxData},
    track_tx::TrackTxManager,
    utils::web3::Web3Utils,
};
use crate::utils::helpers::convert_string_address_to_alloy_address;
use crate::utils::signer::Signer;
use alloy::primitives::{Address, Bytes, TxHash, U256};
use alloy::providers::Provider;
use alloy::rpc::types::{TransactionReceipt, TransactionRequest};
use eyre::{Result, eyre};
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

pub struct Aggregator {
    approval: ApprovalManager,
    swap: SwapManager,
    tracker: TrackTxManager,
    web3: Arc<Web3Utils>,
}

impl Aggregator {
    pub fn new(rpc_url: String, chain_id: String) -> Result<Self> {
        let web3 = Arc::new(Web3Utils::new(rpc_url, chain_id)?);

        Ok(Self {
            approval: ApprovalManager::new(web3.clone()),
            swap: SwapManager::new(web3.clone()),
            tracker: TrackTxManager::new(web3.clone()),
            web3,
        })
    }

    pub async fn execute_swap(
        &self,
        native_token_address: Address,
        from_token: Address,
        to_token: Address,
        amount: U256,
        slippage: String,
    ) -> Result<TransactionReceipt> {
        println!("Executing Swap...");

        // Check allowance (skip for native token)
        if from_token != native_token_address {
            self.approve_if_needed(from_token, amount).await?;
        }

        let signer = self.web3.get_signer();
        let wallet = signer.wallet_address;

        let swap_tx = self
            .build_swap_transaction(from_token, to_token, amount, wallet, slippage)
            .await?;

        let receipt = self.send_transaction(signer, swap_tx).await?;
        self.track_tx_until_confirmed(receipt.transaction_hash)
            .await?;

        Ok(receipt)
    }

    async fn approve_if_needed(&self, token_address: Address, amount: U256) -> Result<()> {
        if let Some(tx_hash) = self.approval.approve_token(token_address, amount).await? {
            println!("Approval tx: {}", tx_hash);
        }
        Ok(())
    }

    async fn build_swap_transaction(
        &self,
        from_token: Address,
        to_token: Address,
        amount: U256,
        wallet: Address,
        slippage: String,
    ) -> Result<TransactionRequest> {
        println!("Building swap transaction...");

        let swap_data = self
            .swap
            .get_swap_transaction(from_token, to_token, amount, wallet, slippage)
            .await?;

        let (tx_to_address, calldata) = self.parse_swap_tx_data(swap_data.tx)?;

        let (gas_limit, nonce, gas_price) = self
            .get_tx_params(wallet, tx_to_address, calldata.clone())
            .await?;

        let tx = self
            .web3
            .build_tx_request(tx_to_address, calldata, gas_limit, nonce, gas_price);

        Ok(tx)
    }

    fn parse_swap_tx_data(&self, tx_data: Option<SwapTxData>) -> Result<(Address, Bytes)> {
        let tx_data = tx_data.ok_or(eyre::eyre!("Failed to get swap tx data"))?;

        let tx_to_address = convert_string_address_to_alloy_address(
            tx_data.to.ok_or(eyre!("Missing tx `to` address"))?,
        );

        // Convert tx `data` field from String to Bytes to be used as calldata
        let calldata = Bytes::from_str(&tx_data.data.ok_or(eyre!("Missing tx 'data' field"))?)
            .map_err(|e| eyre!("Failed to parse calldata: {}", e))?;

        Ok((tx_to_address, calldata))
    }

    async fn get_tx_params(
        &self,
        wallet_address: Address,
        tx_to_address: Address,
        calldata: Bytes,
    ) -> Result<(u64, u64, u128)> {
        let gas_limit = self
            .web3
            .estimate_gas(wallet_address, tx_to_address, calldata.clone())
            .await?;

        let nonce = self.web3.get_nonce(wallet_address).await?;
        let gas_price = self.web3.gas_price().await?;

        Ok((gas_limit, nonce, gas_price))
    }

    async fn send_transaction(
        &self,
        signer: Signer,
        tx: TransactionRequest,
    ) -> Result<TransactionReceipt> {
        println!("Sending transaction...");
        let signed_provider = self.web3.create_signed_provider(signer)?;
        let pending_tx = signed_provider.send_transaction(tx).await?;
        let receipt = pending_tx.get_receipt().await?;
        println!("Swap Tx Hash: {}", receipt.transaction_hash);

        Ok(receipt)
    }

    async fn track_tx_until_confirmed(&self, tx_hash: TxHash) -> Result<()> {
        let interval_in_secs = 5;
        let max_attempts = 20;
        let poll_result = self
            .tracker
            .poll_transaction_until_finalized(
                tx_hash,
                Duration::from_secs(interval_in_secs),
                max_attempts,
            )
            .await?;

        println!("Swap status: {:?}", poll_result.status);

        Ok(())
    }
}
