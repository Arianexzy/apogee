use crate::api::okx::swap::SwapManager;
use crate::api::okx::utils::web3::Web3Utils;
use crate::api::okx::{approval::ApprovalManager, quote::QuoteManager};
use alloy::primitives::{Address, B256, Bytes, U256};
use alloy::providers::{Provider, ProviderBuilder};
use alloy::rpc::types::{TransactionReceipt, TransactionRequest};
use eyre::Result;
use std::str::FromStr;
use std::sync::Arc;

pub struct Aggregator {
    pub approval_manager: ApprovalManager,
    pub quote_manager: QuoteManager,
    pub swap_manager: SwapManager,
}

impl Aggregator {
    pub fn new(rpc_url: String, chain_id: String) -> Result<Self> {
        let web3 = Arc::new(Web3Utils::new(rpc_url, chain_id)?);

        Ok(Self {
            approval_manager: ApprovalManager::new(web3.clone()),
            quote_manager: QuoteManager::new(web3.clone()),
            swap_manager: SwapManager::new(web3),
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

        // Create signer and derive wallet address
        let signer = self.swap_manager.web3.get_signer();
        let wallet_address = signer.wallet_address;

        // Check allowance and approve if necessary (skip for native token)
        if from_token != native_token_address {
            self.approval_manager
                .approve_token(from_token, amount)
                .await?;
        }

        // Get swap transaction data
        let swap_data = self
            .swap_manager
            .get_swap_transaction(from_token, to_token, amount, wallet_address, slippage)
            .await?;
        // TODO: Error handle this properly and avoid the unwrap
        let tx_data = swap_data.tx.ok_or("Failed to get swap tx data").unwrap();
        println!("Swap Tx data received.");

        // Convert tx `to` field from String to Address
        let tx_to_address =
            Address::parse_checksummed(tx_data.to.unwrap(), None).expect("valid checksum");

        // Convert tx `data` field from String to Bytes to be used as calldata
        let calldata = Bytes::from_str(&tx_data.data.unwrap())?;

        // Get Web3 data needed for transaction
        let gas_limit = self
            .swap_manager
            .web3
            .estimate_gas(wallet_address, tx_to_address, calldata.clone())
            .await?;
        println!("Gas Limit received.");

        let nonce = self.swap_manager.web3.get_nonce(wallet_address).await?;
        println!("Nonce received.");

        let gas_price = self.swap_manager.web3.gas_price().await?;
        println!("Gas price received.");

        // Create signed provider for sending
        let signed_provider = ProviderBuilder::new()
            .wallet(signer.signing_key)
            .connect_http(self.swap_manager.web3.rpc_url().parse()?);

        // Build tx request
        let tx = TransactionRequest::default()
            .to(tx_to_address)
            .input(calldata.into())
            .value(U256::ZERO)
            .gas_limit(gas_limit)
            .gas_price(gas_price)
            .nonce(nonce);

        // Send tx and wait for receipt
        println!("Sending transaction...");
        let pending_tx = signed_provider.send_transaction(tx).await?;
        let receipt = pending_tx.get_receipt().await?;

        println!("Transaction Successful.");
        println!("Tx Hash: {}", receipt.transaction_hash);
        Ok(receipt)
    }

    pub async fn approve_token(
        &self,
        token_address: Address,
        amount: U256,
    ) -> Result<Option<B256>> {
        Ok(self
            .approval_manager
            .approve_token(token_address, amount)
            .await?)
    }

    pub async fn get_swap_quote(
        &self,
        from_token: Address,
        to_token: Address,
        amount: U256,
        slippage: String,
    ) -> Result<()> {
        let quote_data = self
            .quote_manager
            .get_swap_quote(from_token, to_token, amount, slippage)
            .await?;

        println!("Quote Data: {:?}", quote_data);

        Ok(())
    }

    pub async fn get_swap_transaction(
        &self,
        from_token: Address,
        to_token: Address,
        amount: U256,
        wallet_address: Address,
        slippage: String,
    ) -> Result<()> {
        let swap_data = self
            .swap_manager
            .get_swap_transaction(from_token, to_token, amount, wallet_address, slippage)
            .await?;

        println!("Swap Data: {:?}", swap_data);

        Ok(())
    }
}
