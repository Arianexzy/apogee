use std::any::type_name;

use alloy::{
    network::{AnyTransactionReceipt, Network, ReceiptResponse},
    primitives::{B256, Log},
    providers::PendingTransactionBuilder,
    rpc::types::TransactionReceipt,
    sol_types::SolEvent,
};
use eyre::{Result, eyre};
use op_alloy::rpc_types::OpTransactionReceipt;
use tokio::time::timeout;

use crate::chains::ReceiptPolicy;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransactionOutcome {
    pub tx_hash: B256,
    pub gas_used: u64,
}

#[derive(Debug)]
pub struct TransactionEvent<T> {
    pub outcome: TransactionOutcome,
    pub log: Log<T>,
}

pub trait DecodableReceipt: ReceiptResponse {
    fn decoded_event<T>(&self) -> Option<Log<T>>
    where
        T: SolEvent;
}

pub async fn wait_for_receipt<N>(
    pending: PendingTransactionBuilder<N>,
    policy: ReceiptPolicy,
) -> Result<TransactionOutcome>
where
    N: Network,
    N::ReceiptResponse: DecodableReceipt,
{
    let receipt = confirmed_receipt(pending, policy).await?;
    Ok(transaction_outcome(&receipt))
}

pub async fn wait_for_event<N, T>(
    pending: PendingTransactionBuilder<N>,
    policy: ReceiptPolicy,
) -> Result<TransactionEvent<T>>
where
    N: Network,
    N::ReceiptResponse: DecodableReceipt,
    T: SolEvent,
{
    let receipt = confirmed_receipt(pending, policy).await?;
    let event_name = type_name::<T>().rsplit("::").next().unwrap_or("event");
    let log = receipt
        .decoded_event::<T>()
        .ok_or_else(|| eyre!("transaction did not emit expected {event_name} event"))?;

    Ok(TransactionEvent {
        outcome: transaction_outcome(&receipt),
        log,
    })
}

impl DecodableReceipt for TransactionReceipt {
    fn decoded_event<T>(&self) -> Option<Log<T>>
    where
        T: SolEvent,
    {
        self.decoded_log::<T>()
    }
}

impl DecodableReceipt for AnyTransactionReceipt {
    fn decoded_event<T>(&self) -> Option<Log<T>>
    where
        T: SolEvent,
    {
        self.0.inner.decoded_log::<T>()
    }
}

impl DecodableReceipt for OpTransactionReceipt {
    fn decoded_event<T>(&self) -> Option<Log<T>>
    where
        T: SolEvent,
    {
        self.inner.decoded_log::<T>()
    }
}

async fn confirmed_receipt<N>(
    pending: PendingTransactionBuilder<N>,
    policy: ReceiptPolicy,
) -> Result<N::ReceiptResponse>
where
    N: Network,
    N::ReceiptResponse: DecodableReceipt,
{
    let broadcast_hash = *pending.tx_hash();
    tracing::info!(tx_hash = %broadcast_hash, "transaction broadcast");

    let receipt = timeout(
        policy.timeout,
        pending
            .with_required_confirmations(policy.confirmations)
            .get_receipt(),
    )
    .await
    .map_err(|_| eyre!("timed out waiting for transaction receipt: {broadcast_hash}"))??;

    if !ReceiptResponse::status(&receipt) {
        return Err(eyre!(
            "transaction reverted: {} (gas used: {})",
            ReceiptResponse::transaction_hash(&receipt),
            ReceiptResponse::gas_used(&receipt)
        ));
    }

    Ok(receipt)
}

fn transaction_outcome(receipt: &impl DecodableReceipt) -> TransactionOutcome {
    TransactionOutcome {
        tx_hash: ReceiptResponse::transaction_hash(receipt),
        gas_used: ReceiptResponse::gas_used(receipt),
    }
}

#[cfg(test)]
mod tests {
    use alloy::{
        primitives::{U256, address, b256},
        sol,
    };
    use serde::de::DeserializeOwned;
    use serde_json::json;

    use super::*;

    sol! {
        #[derive(serde::Deserialize)]
        event Transfer(address indexed from, address indexed to, uint256 value);
    }

    fn receipt_fixture<T: DeserializeOwned>() -> T {
        // This is the common JSON-RPC receipt shape returned by Ethereum-compatible,
        // AnyNetwork, and OP-stack providers. The extra Base field verifies that
        // AnyNetwork continues to tolerate and retain chain-specific response data.
        serde_json::from_value(json!({
            "transactionHash": "0x1111111111111111111111111111111111111111111111111111111111111111",
            "transactionIndex": "0x0",
            "blockHash": "0x2222222222222222222222222222222222222222222222222222222222222222",
            "blockNumber": "0x1",
            "from": "0x3333333333333333333333333333333333333333",
            "to": "0x4444444444444444444444444444444444444444",
            "cumulativeGasUsed": "0x5208",
            "gasUsed": "0x5208",
            "contractAddress": null,
            "logs": [{
                "address": "0x5555555555555555555555555555555555555555",
                "topics": [
                    "0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef",
                    "0x0000000000000000000000003333333333333333333333333333333333333333",
                    "0x0000000000000000000000004444444444444444444444444444444444444444"
                ],
                "data": "0x000000000000000000000000000000000000000000000000000000000000002a",
                "blockHash": "0x2222222222222222222222222222222222222222222222222222222222222222",
                "blockNumber": "0x1",
                "transactionHash": "0x1111111111111111111111111111111111111111111111111111111111111111",
                "transactionIndex": "0x0",
                "logIndex": "0x0",
                "removed": false
            }],
            "logsBloom": format!("0x{}", "00".repeat(256)),
            "status": "0x1",
            "type": "0x0",
            "effectiveGasPrice": "0x1",
            "l1Fee": "0x2a"
        }))
        .expect("valid receipt fixture")
    }

    fn assert_decodable_receipt(receipt: &impl DecodableReceipt) {
        assert!(receipt.status());
        assert_eq!(
            receipt.transaction_hash(),
            b256!("1111111111111111111111111111111111111111111111111111111111111111")
        );
        assert_eq!(receipt.gas_used(), 21_000);

        let transfer = receipt
            .decoded_event::<Transfer>()
            .expect("transfer event should decode");
        assert_eq!(
            transfer.data.from,
            address!("3333333333333333333333333333333333333333")
        );
        assert_eq!(
            transfer.data.to,
            address!("4444444444444444444444444444444444444444")
        );
        assert_eq!(transfer.data.value, U256::from(42));
    }

    #[test]
    fn decodes_ethereum_receipts() {
        assert_decodable_receipt(&receipt_fixture::<TransactionReceipt>());
    }

    #[test]
    fn decodes_any_network_receipts() {
        assert_decodable_receipt(&receipt_fixture::<AnyTransactionReceipt>());
    }

    #[test]
    fn decodes_optimism_receipts() {
        assert_decodable_receipt(&receipt_fixture::<OpTransactionReceipt>());
    }
}
