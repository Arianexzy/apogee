use std::any::type_name;

use alloy::{
    network::Network,
    primitives::{B256, Log},
    providers::PendingTransactionBuilder,
    sol_types::SolEvent,
};
use alloy_network::{AnyTransactionReceipt, ReceiptResponse as AlloyReceiptResponse};
use alloy_rpc_types::TransactionReceipt;
use eyre::{Result, eyre};
use op_alloy_network::ReceiptResponse as OpReceiptResponse;
use op_alloy_rpc_types::OpTransactionReceipt;
use serde::Deserialize;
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

pub trait DecodableReceipt {
    fn succeeded(&self) -> bool;
    fn transaction_hash(&self) -> B256;
    fn gas_used(&self) -> u64;
    fn decoded_event<T>(&self) -> Option<Log<T>>
    where
        T: SolEvent + for<'de> Deserialize<'de> + 'static;
}

impl DecodableReceipt for TransactionReceipt {
    fn succeeded(&self) -> bool {
        AlloyReceiptResponse::status(self)
    }

    fn transaction_hash(&self) -> B256 {
        AlloyReceiptResponse::transaction_hash(self)
    }

    fn gas_used(&self) -> u64 {
        AlloyReceiptResponse::gas_used(self)
    }

    fn decoded_event<T>(&self) -> Option<Log<T>>
    where
        T: SolEvent + for<'de> Deserialize<'de> + 'static,
    {
        self.decoded_log::<T>()
    }
}

impl DecodableReceipt for AnyTransactionReceipt {
    fn succeeded(&self) -> bool {
        AlloyReceiptResponse::status(self)
    }

    fn transaction_hash(&self) -> B256 {
        AlloyReceiptResponse::transaction_hash(self)
    }

    fn gas_used(&self) -> u64 {
        AlloyReceiptResponse::gas_used(self)
    }

    fn decoded_event<T>(&self) -> Option<Log<T>>
    where
        T: SolEvent + for<'de> Deserialize<'de> + 'static,
    {
        self.decoded_log::<T>()
    }
}

impl DecodableReceipt for OpTransactionReceipt {
    fn succeeded(&self) -> bool {
        OpReceiptResponse::status(self)
    }

    fn transaction_hash(&self) -> B256 {
        OpReceiptResponse::transaction_hash(self)
    }

    fn gas_used(&self) -> u64 {
        OpReceiptResponse::gas_used(self)
    }

    fn decoded_event<T>(&self) -> Option<Log<T>>
    where
        T: SolEvent + for<'de> Deserialize<'de> + 'static,
    {
        self.inner.decoded_log::<T>()
    }
}

pub async fn wait_for_receipt<N>(
    pending: PendingTransactionBuilder<N>,
    policy: ReceiptPolicy,
) -> Result<TransactionOutcome>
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

    if !receipt.succeeded() {
        return Err(eyre!(
            "transaction reverted: {} (gas used: {})",
            DecodableReceipt::transaction_hash(&receipt),
            DecodableReceipt::gas_used(&receipt)
        ));
    }

    Ok(TransactionOutcome {
        tx_hash: DecodableReceipt::transaction_hash(&receipt),
        gas_used: DecodableReceipt::gas_used(&receipt),
    })
}

pub async fn wait_for_event<N, T>(
    pending: PendingTransactionBuilder<N>,
    policy: ReceiptPolicy,
) -> Result<TransactionEvent<T>>
where
    N: Network,
    N::ReceiptResponse: DecodableReceipt,
    T: SolEvent + for<'de> Deserialize<'de> + 'static,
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

    if !receipt.succeeded() {
        return Err(eyre!(
            "transaction reverted: {} (gas used: {})",
            DecodableReceipt::transaction_hash(&receipt),
            DecodableReceipt::gas_used(&receipt)
        ));
    }

    let event_name = type_name::<T>().rsplit("::").next().unwrap_or("event");
    let log = receipt
        .decoded_event::<T>()
        .ok_or_else(|| eyre!("transaction did not emit expected {event_name} event"))?;

    Ok(TransactionEvent {
        outcome: TransactionOutcome {
            tx_hash: DecodableReceipt::transaction_hash(&receipt),
            gas_used: DecodableReceipt::gas_used(&receipt),
        },
        log,
    })
}
