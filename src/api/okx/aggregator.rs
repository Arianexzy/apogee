use crate::api::okx::{
    approval::ApprovalManager,
    swap::{SwapManager, SwapTxData},
    track_tx::{TrackTxManager, TxStatus},
    utils::web3::Web3,
};
use crate::utils::helpers::convert_string_address_to_alloy_address;
use alloy::{
    primitives::{Address, Bytes, TxHash, U256},
    providers::Provider,
    rpc::types::{TransactionReceipt, TransactionRequest},
};
use eyre::{Context, Result, eyre};
use std::{str::FromStr, sync::Arc, time::Duration};
use tokio::time::sleep;

pub struct Aggregator {
    approval: ApprovalManager,
    swap: SwapManager,
    tracker: TrackTxManager,
    web3: Arc<Web3>,
}

impl Aggregator {
    pub fn new(rpc_url: String, chain_id: String) -> Result<Self> {
        let web3 = Arc::new(Web3::new(rpc_url, chain_id)?);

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
    ) -> Result<TransactionReceipt> {
        println!("--- Swapping From: {} -> To: {}", from_token, to_token);

        if from_token != native_token_address {
            self.approve_if_needed(from_token, amount).await?;
        }

        let wallet = self.web3.app.wallet_address;
        let slippage = self.web3.app.slippage.clone();

        self.execute_swap_with_retry(from_token, to_token, amount, wallet, slippage)
            .await
    }

    async fn execute_swap_with_retry(
        &self,
        from_token: Address,
        to_token: Address,
        amount: U256,
        wallet: Address,
        slippage: String,
    ) -> Result<TransactionReceipt> {
        let max_retries = 3;

        for attempt in 1..=max_retries {
            println!("🔄 Executing Swap (Attempt {}/{})", attempt, max_retries);

            match self
                .attempt_single_swap(from_token, to_token, amount, wallet, &slippage)
                .await
            {
                Ok(receipt) => return Ok(receipt),
                Err(e) => {
                    println!("⚠️ Attempt {} failed: {:#}", attempt, e);

                    if attempt == max_retries {
                        return Err(e.wrap_err("Max swap retries exceeded"));
                    }

                    // Linear backoff
                    sleep(Duration::from_secs(3)).await;
                }
            }
        }

        Err(eyre!("Swap failed"))
    }

    async fn attempt_single_swap(
        &self,
        from_token: Address,
        to_token: Address,
        amount: U256,
        wallet: Address,
        slippage: &str,
    ) -> Result<TransactionReceipt> {
        // 1. Get Quote & Build Tx
        let swap_tx = self
            .build_swap_transaction(from_token, to_token, amount, wallet, slippage.to_string())
            .await
            .wrap_err("Failed to build swap transaction")?;

        // 2. Send Tx
        println!("Sending transaction...");
        let signed_provider = self.web3.create_signed_provider(&self.web3.app.signer)?;
        let pending_tx = signed_provider
            .send_transaction(swap_tx)
            .await
            .wrap_err("Network error sending swap")?;

        let tx_hash = *pending_tx.tx_hash();
        println!("Swap Tx Hash: {}", tx_hash);

        // 3. Track Confirmation
        self.track_tx_until_confirmed(tx_hash)
            .await
            .wrap_err("Error tracking transaction")?;

        // 4. Verify Receipt Status
        let receipt = pending_tx
            .get_receipt()
            .await
            .wrap_err("Failed to fetch receipt")?;

        if !receipt.status() {
            return Err(eyre!("Swap reverted on-chain (likely slippage)"));
        }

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
        let swap_data = self
            .swap
            .get_swap_transaction(from_token, to_token, amount, wallet, slippage)
            .await?;

        let (tx_to_address, calldata) = self.parse_swap_tx_data(swap_data.tx)?;

        let (gas_limit, nonce, gas_price) = self
            .web3
            .get_web3_params(wallet, tx_to_address, calldata.clone())
            .await?;

        Ok(self
            .web3
            .build_tx_request(tx_to_address, calldata, gas_limit, nonce, gas_price))
    }

    fn parse_swap_tx_data(&self, tx_data: Option<SwapTxData>) -> Result<(Address, Bytes)> {
        let tx_data = tx_data.ok_or(eyre!("Failed to get swap tx data"))?;

        let tx_to_address = convert_string_address_to_alloy_address(
            tx_data.to.ok_or(eyre!("Missing tx `to` address"))?,
        )?;

        let calldata = Bytes::from_str(&tx_data.data.ok_or(eyre!("Missing tx 'data' field"))?)
            .map_err(|e| eyre!("Failed to parse calldata: {}", e))?;

        Ok((tx_to_address, calldata))
    }

    async fn track_tx_until_confirmed(&self, tx_hash: TxHash) -> Result<()> {
        let poll_result = self
            .tracker
            .poll_transaction_until_finalized(tx_hash, Duration::from_secs(5), 20)
            .await?;

        println!("Swap status: {:?}", poll_result.status);

        match poll_result.status {
            TxStatus::Success => Ok(()),
            TxStatus::Failure => Err(eyre!("Transaction status: Failure")),
            TxStatus::NotFound => Err(eyre!("Transaction dropped/not found")),
            TxStatus::Unknown(s) => Err(eyre!("Transaction status unknown: {}", s)),
            _ => Ok(()),
        }
    }
}
