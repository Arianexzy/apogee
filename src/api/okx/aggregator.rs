use std::{str::FromStr, sync::Arc};

use alloy::{
    network::{Network, TransactionBuilder},
    primitives::{Address, Bytes, U256},
    providers::Provider,
};
use eyre::{Context, Result};

use crate::{
    chains::{
        Chain,
        receipt::{DecodableReceipt, TransactionOutcome, wait_for_receipt},
    },
    config::{app::SlippageBps, external_apis::OkxConfig},
    contracts::IERC20,
};

use super::{
    approval::{ApproveParams, ApproveTransactionData},
    client::OkxClient,
    swap::{SwapData, SwapParams, SwapTransactionData},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwapOutcome {
    pub transaction: TransactionOutcome,
    pub minimum_received: Option<U256>,
    pub quoted_received: Option<U256>,
}

pub struct Aggregator<C: Chain, P> {
    chain: C,
    provider: Arc<P>,
    wallet: Address,
    slippage: SlippageBps,
    client: OkxClient,
}

impl<C, P> Aggregator<C, P>
where
    C: Chain,
    P: Provider<C::Network>,
    <C::Network as Network>::ReceiptResponse: DecodableReceipt,
{
    pub fn new(
        chain: C,
        provider: Arc<P>,
        wallet: Address,
        slippage: SlippageBps,
        config: OkxConfig,
    ) -> Result<Self> {
        Ok(Self {
            chain,
            provider,
            wallet,
            slippage,
            client: OkxClient::new(config)?,
        })
    }

    pub async fn execute_swap(
        &self,
        from_token: Address,
        to_token: Address,
        amount: U256,
    ) -> Result<SwapOutcome> {
        if amount == U256::ZERO {
            eyre::bail!("swap amount must be greater than zero");
        }
        if from_token == to_token {
            eyre::bail!("swap tokens must be different");
        }

        if from_token != self.chain.metadata().native_token {
            self.approve_if_needed(from_token, amount).await?;
        }

        let params = SwapParams {
            chain_index: self.chain.metadata().id.to_string(),
            from_token,
            to_token,
            amount,
            wallet_address: self.wallet,
            slippage_percent: self.slippage.as_percent_string(),
        };
        let data: SwapData = self.client.get_one("swap", &params).await?;
        self.validate_router_result(&data)?;
        let minimum_received = data
            .tx
            .min_receive_amount
            .as_deref()
            .map(parse_u256)
            .transpose()?;
        let quoted_received = data
            .router_result
            .as_ref()
            .and_then(|result| result.to_token_amount.as_deref())
            .map(parse_u256)
            .transpose()?;
        let transaction = self
            .send_swap_transaction(from_token, amount, data.tx)
            .await?;

        Ok(SwapOutcome {
            transaction,
            minimum_received,
            quoted_received,
        })
    }

    async fn approve_if_needed(&self, token: Address, amount: U256) -> Result<()> {
        let params = ApproveParams {
            chain_index: self.chain.metadata().id.to_string(),
            token_contract_address: token,
            approve_amount: amount.to_string(),
        };
        let approval: ApproveTransactionData =
            self.client.get_one("approve-transaction", &params).await?;
        let spender = approval
            .dex_contract_address
            .parse::<Address>()
            .wrap_err("OKX returned an invalid approval spender")?;
        if spender == Address::ZERO {
            eyre::bail!("OKX returned the zero address as approval spender");
        }

        let token_contract = IERC20::new(token, Arc::clone(&self.provider));
        let allowance = token_contract
            .allowance(self.wallet, spender)
            .call()
            .await?;
        if allowance >= amount {
            return Ok(());
        }

        if allowance > U256::ZERO {
            let pending = token_contract.approve(spender, U256::ZERO).send().await?;
            wait_for_receipt(pending, self.chain.metadata().receipt_policy).await?;
        }

        let pending = token_contract.approve(spender, amount).send().await?;
        wait_for_receipt(pending, self.chain.metadata().receipt_policy).await?;
        Ok(())
    }

    async fn send_swap_transaction(
        &self,
        from_token: Address,
        amount: U256,
        data: SwapTransactionData,
    ) -> Result<TransactionOutcome> {
        if let Some(from) = data.from {
            let from = from
                .parse::<Address>()
                .wrap_err("OKX returned an invalid transaction sender")?;
            if from != self.wallet {
                eyre::bail!("OKX transaction sender does not match the configured wallet");
            }
        }

        let target = data
            .to
            .parse::<Address>()
            .wrap_err("OKX returned an invalid transaction target")?;
        if target == Address::ZERO {
            eyre::bail!("OKX returned the zero address as transaction target");
        }
        let calldata =
            Bytes::from_str(&data.data).wrap_err("OKX returned invalid swap calldata")?;
        if calldata.is_empty() {
            eyre::bail!("OKX returned empty swap calldata");
        }
        let value = data
            .value
            .as_deref()
            .map(parse_u256)
            .transpose()?
            .unwrap_or_default();
        validate_swap_value(
            from_token == self.chain.metadata().native_token,
            amount,
            value,
        )?;

        let transaction = self.build_transaction(target, calldata, value).await?;
        let pending = self.provider.send_transaction(transaction).await?;
        wait_for_receipt(pending, self.chain.metadata().receipt_policy).await
    }

    async fn build_transaction(
        &self,
        target: Address,
        calldata: Bytes,
        value: U256,
    ) -> Result<<C::Network as Network>::TransactionRequest> {
        let transaction = <C::Network as Network>::TransactionRequest::default()
            .with_from(self.wallet)
            .with_to(target)
            .with_input(calldata)
            .with_value(value);
        let gas = self.provider.estimate_gas(transaction.clone()).await?;
        Ok(transaction.with_gas_limit(gas.saturating_mul(120) / 100))
    }

    fn validate_router_result(&self, data: &SwapData) -> Result<()> {
        if let Some(chain_index) = data
            .router_result
            .as_ref()
            .and_then(|result| result.chain_index.as_deref())
            && chain_index != self.chain.metadata().id.to_string()
        {
            eyre::bail!("OKX swap response is for an unexpected chain: {chain_index}");
        }
        Ok(())
    }
}

fn parse_u256(value: &str) -> Result<U256> {
    if let Some(hex) = value.strip_prefix("0x") {
        U256::from_str_radix(hex, 16)
            .wrap_err_with(|| format!("invalid hexadecimal amount: {value}"))
    } else {
        value
            .parse::<U256>()
            .wrap_err_with(|| format!("invalid decimal amount: {value}"))
    }
}

fn validate_swap_value(is_native: bool, amount: U256, value: U256) -> Result<()> {
    if is_native && value != amount {
        eyre::bail!(
            "native-token swap value does not match the requested amount: {value} != {amount}"
        );
    }
    if !is_native && value != U256::ZERO {
        eyre::bail!("ERC-20 swap transaction unexpectedly transfers native value");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_decimal_and_hex_amounts() {
        assert_eq!(parse_u256("42").expect("decimal"), U256::from(42));
        assert_eq!(parse_u256("0x2a").expect("hex"), U256::from(42));
        assert!(parse_u256("nope").is_err());
    }

    #[test]
    fn rejects_unexpected_native_value() {
        let amount = U256::from(42);
        assert!(validate_swap_value(true, amount, amount).is_ok());
        assert!(validate_swap_value(true, amount, U256::ZERO).is_err());
        assert!(validate_swap_value(false, amount, U256::ZERO).is_ok());
        assert!(validate_swap_value(false, amount, U256::from(1)).is_err());
    }
}
