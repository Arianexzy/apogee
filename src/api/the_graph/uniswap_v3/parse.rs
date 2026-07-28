//! Wire → domain conversion and structural validation.
//!
//! Numeric Subgraph fields may arrive as JSON numbers or strings; helpers below
//! accept both and reject missing, non-finite, or out-of-range values.

use std::str::FromStr;

use alloy::primitives::{Address, aliases::U160};
use eyre::{Context, Result};
use serde_json::Value;

use crate::{
    api::the_graph::{
        client::SubgraphMeta,
        uniswap_v3::{
            types::PoolHourRecord,
            wire::{PoolHourPageData, PoolHourWire, TokenWire},
        },
    },
    chains::ChainName,
    screening::{DexProtocol, PoolKey, TokenMetadata},
};

/// Ensure a page's `_meta` matches the pinned Subgraph snapshot.
///
/// Every paginated request is block-pinned; deployment and block number must
/// equal the values from the initial `_meta` query for the whole scan.
///
/// # Errors
///
/// Missing `_meta`, empty deployment, or any block/deployment mismatch.
pub(super) fn validate_page_meta(page: &PoolHourPageData, expected: &SubgraphMeta) -> Result<()> {
    let meta = page
        .meta
        .as_ref()
        .ok_or_else(|| eyre::eyre!("poolHourDatas page missing _meta"))?;
    let deployment = meta
        .deployment
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| eyre::eyre!("poolHourDatas page missing deployment"))?;
    if deployment != expected.deployment {
        eyre::bail!(
            "poolHourDatas page deployment {deployment} does not match pinned deployment {}",
            expected.deployment
        );
    }
    let block_number = parse_u64_value(
        meta.block.as_ref().and_then(|block| block.number.as_ref()),
        "page _meta.block.number",
    )?;
    if block_number != expected.block_number {
        eyre::bail!(
            "poolHourDatas page block {block_number} does not match pinned block {}",
            expected.block_number
        );
    }
    Ok(())
}

/// Parse one `PoolHourData` wire row into a typed [`PoolHourRecord`].
///
/// # Errors
///
/// Invalid addresses, empty symbols, or numeric fields that do not fit the
/// target types / are non-finite.
pub(super) fn parse_pool_hour_row(chain: ChainName, row: &PoolHourWire) -> Result<PoolHourRecord> {
    if row.id.trim().is_empty() {
        eyre::bail!("poolHourDatas row missing id");
    }
    let pool_address = parse_address(&row.pool.id, "pool.id")?;
    let token0 = parse_token(&row.pool.token0, "token0")?;
    let token1 = parse_token(&row.pool.token1, "token1")?;
    if token0.symbol.trim().is_empty() || token1.symbol.trim().is_empty() {
        eyre::bail!("pool {pool_address} has empty token symbol");
    }

    Ok(PoolHourRecord {
        key: PoolKey {
            chain,
            protocol: DexProtocol::UniswapV3,
            address: pool_address,
        },
        entity_id: row.id.clone(),
        period_start_unix: parse_i64_value(Some(&row.period_start_unix), "periodStartUnix")?,
        created_at_unix: parse_i64_value(
            Some(&row.pool.created_at_timestamp),
            "pool.createdAtTimestamp",
        )?,
        token0,
        token1,
        fee_tier_ppm: parse_u32_value(Some(&row.pool.fee_tier), "pool.feeTier")?,
        tick: parse_i32_value(Some(&row.tick), "tick")?,
        sqrt_price_x96: parse_u160_value(Some(&row.sqrt_price), "sqrtPrice")?,
        liquidity: parse_u128_value(Some(&row.liquidity), "liquidity")?,
        tvl_usd: parse_usd_value(Some(&row.tvl_usd), "tvlUSD")?,
        volume_usd: parse_usd_value(Some(&row.volume_usd), "volumeUSD")?,
        fees_usd: parse_usd_value(Some(&row.fees_usd), "feesUSD")?,
        transaction_count: parse_u64_value(Some(&row.tx_count), "txCount")?,
    })
}

/// Parse nested token metadata (`token0` / `token1`).
fn parse_token(wire: &TokenWire, field: &str) -> Result<TokenMetadata> {
    Ok(TokenMetadata {
        address: parse_address(&wire.id, &format!("{field}.id"))?,
        symbol: wire.symbol.clone(),
        decimals: parse_u8_value(Some(&wire.decimals), &format!("{field}.decimals"))?,
    })
}

/// Parse a hex EVM address string.
fn parse_address(value: &str, field: &str) -> Result<Address> {
    let value = value.trim();
    Address::from_str(value).wrap_err_with(|| format!("invalid address for {field}: {value}"))
}

/// Parse an unsigned integer that must fit in `u8` (e.g. token decimals).
fn parse_u8_value(value: Option<&Value>, field: &str) -> Result<u8> {
    let number = parse_u64_value(value, field)?;
    u8::try_from(number).wrap_err_with(|| format!("{field} does not fit u8: {number}"))
}

/// Parse an unsigned integer that must fit in `u32` (e.g. fee tier ppm).
fn parse_u32_value(value: Option<&Value>, field: &str) -> Result<u32> {
    let number = parse_u64_value(value, field)?;
    u32::try_from(number).wrap_err_with(|| format!("{field} does not fit u32: {number}"))
}

/// Parse a signed integer that must fit in `i32` (e.g. tick).
fn parse_i32_value(value: Option<&Value>, field: &str) -> Result<i32> {
    let number = parse_i64_value(value, field)?;
    i32::try_from(number).wrap_err_with(|| format!("{field} does not fit i32: {number}"))
}

/// Parse a `u64` from a JSON number or decimal string.
fn parse_u64_value(value: Option<&Value>, field: &str) -> Result<u64> {
    let value = value.ok_or_else(|| eyre::eyre!("{field} is missing"))?;
    match value {
        Value::Number(number) => number
            .as_u64()
            .ok_or_else(|| eyre::eyre!("{field} is not a u64: {number}")),
        Value::String(text) => text
            .trim()
            .parse::<u64>()
            .wrap_err_with(|| format!("{field} is not a u64: {text}")),
        other => eyre::bail!("{field} has unsupported type: {other}"),
    }
}

/// Parse an `i64` from a JSON number or decimal string.
fn parse_i64_value(value: Option<&Value>, field: &str) -> Result<i64> {
    let value = value.ok_or_else(|| eyre::eyre!("{field} is missing"))?;
    match value {
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_u64().and_then(|n| i64::try_from(n).ok()))
            .ok_or_else(|| eyre::eyre!("{field} is not an i64: {number}")),
        Value::String(text) => text
            .trim()
            .parse::<i64>()
            .wrap_err_with(|| format!("{field} is not an i64: {text}")),
        other => eyre::bail!("{field} has unsupported type: {other}"),
    }
}

/// Parse a `u128` from a JSON number or decimal string (e.g. liquidity).
fn parse_u128_value(value: Option<&Value>, field: &str) -> Result<u128> {
    let value = value.ok_or_else(|| eyre::eyre!("{field} is missing"))?;
    match value {
        Value::Number(number) => number
            .as_u64()
            .map(u128::from)
            .ok_or_else(|| eyre::eyre!("{field} is not a u128: {number}")),
        Value::String(text) => text
            .trim()
            .parse::<u128>()
            .wrap_err_with(|| format!("{field} is not a u128: {text}")),
        other => eyre::bail!("{field} has unsupported type: {other}"),
    }
}

/// Parse a Uniswap `sqrtPriceX96` / similar value into [`U160`].
fn parse_u160_value(value: Option<&Value>, field: &str) -> Result<U160> {
    let value = value.ok_or_else(|| eyre::eyre!("{field} is missing"))?;
    match value {
        Value::Number(number) => {
            let as_u64 = number
                .as_u64()
                .ok_or_else(|| eyre::eyre!("{field} is not a u160-compatible number: {number}"))?;
            Ok(U160::from(as_u64))
        }
        Value::String(text) => {
            let text = text.trim();
            U160::from_str(text).wrap_err_with(|| format!("{field} is not a u160: {text}"))
        }
        other => eyre::bail!("{field} has unsupported type: {other}"),
    }
}

/// Parse a USD amount that must be finite.
///
/// Negative values are allowed: the Uniswap V3 Subgraph occasionally emits
/// negative `tvlUSD` / fee / volume fields for edge-case pools. Downstream
/// aggregation treats non-positive TVL as missing ratios (`N/A`).
fn parse_usd_value(value: Option<&Value>, field: &str) -> Result<f64> {
    let value = value.ok_or_else(|| eyre::eyre!("{field} is missing"))?;
    let number = match value {
        Value::Number(number) => number
            .as_f64()
            .ok_or_else(|| eyre::eyre!("{field} is not a finite f64: {number}"))?,
        Value::String(text) => text
            .trim()
            .parse::<f64>()
            .wrap_err_with(|| format!("{field} is not an f64: {text}"))?,
        other => eyre::bail!("{field} has unsupported type: {other}"),
    };
    if !number.is_finite() {
        eyre::bail!("{field} must be finite: {number}");
    }
    Ok(number)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::the_graph::uniswap_v3::wire::{PoolHourPageData, fixture_page};
    use serde_json::json;

    fn pinned_meta() -> SubgraphMeta {
        SubgraphMeta {
            block_number: 20_000_000,
            block_hash: "0xabc".to_string(),
            block_timestamp_unix: 1_700_001_234,
            deployment: "QmTestDeploymentBaseV3".to_string(),
            has_indexing_errors: false,
        }
    }

    #[test]
    fn decodes_realistic_base_fixture() {
        let page = fixture_page();
        validate_page_meta(&page, &pinned_meta()).expect("meta");
        let records: Vec<_> = page
            .pool_hour_datas
            .iter()
            .map(|row| parse_pool_hour_row(ChainName::Base, row).expect("row"))
            .collect();
        assert_eq!(records.len(), 3);

        let usdc_weth = records
            .iter()
            .find(|r| r.token0.symbol == "USDC" && r.token1.symbol == "WETH")
            .expect("usdc/weth");
        assert_eq!(usdc_weth.token0.decimals, 6);
        assert_eq!(usdc_weth.token1.decimals, 18);
        assert_eq!(usdc_weth.fee_tier_ppm, 3_000);

        let vol_wbtc = records
            .iter()
            .find(|r| r.token0.symbol == "VOL" && r.token1.symbol == "WBTC")
            .expect("vol/wbtc token0 first");
        assert_eq!(vol_wbtc.token0.decimals, 18);
        assert_eq!(vol_wbtc.token1.decimals, 8);
        assert_eq!(vol_wbtc.fee_tier_ppm, 500);
    }

    #[test]
    fn rejects_invalid_address() {
        let mut page = fixture_page();
        page.pool_hour_datas[0].pool.id = "not-an-address".to_string();
        let row = &page.pool_hour_datas[0];
        let error = parse_pool_hour_row(ChainName::Base, row).expect_err("bad address");
        assert!(format!("{error:#}").contains("address"));
    }

    #[test]
    fn rejects_empty_token_symbol() {
        let mut page = fixture_page();
        page.pool_hour_datas[0].pool.token1.symbol = "   ".to_string();
        let row = &page.pool_hour_datas[0];
        let error = parse_pool_hour_row(ChainName::Base, row).expect_err("empty symbol");
        assert!(format!("{error:#}").contains("empty token symbol"));
    }

    #[test]
    fn accepts_negative_usd_from_subgraph() {
        let mut page = fixture_page();
        page.pool_hour_datas[0].tvl_usd = json!(-396.16);
        let row = &page.pool_hour_datas[0];
        let record = parse_pool_hour_row(ChainName::Base, row).expect("negative tvl");
        assert!(record.tvl_usd < 0.0);
    }

    #[test]
    fn rejects_non_finite_usd() {
        let mut page = fixture_page();
        page.pool_hour_datas[0].volume_usd = json!("NaN");
        let row = &page.pool_hour_datas[0];
        let error = parse_pool_hour_row(ChainName::Base, row).expect_err("nan");
        let message = format!("{error:#}");
        assert!(
            message.contains("finite") || message.contains("NaN"),
            "unexpected error: {message}"
        );
    }

    #[test]
    fn rejects_missing_or_null_pool_hour_datas() {
        let missing = r#"{"_meta":{"block":{"number":1},"deployment":"Qm"}}"#;
        assert!(
            serde_json::from_str::<PoolHourPageData>(missing).is_err(),
            "missing poolHourDatas must not deserialize as empty"
        );

        let null_field =
            r#"{"_meta":{"block":{"number":1},"deployment":"Qm"},"poolHourDatas":null}"#;
        assert!(
            serde_json::from_str::<PoolHourPageData>(null_field).is_err(),
            "null poolHourDatas must not deserialize as empty"
        );
    }

    #[test]
    fn accepts_explicit_empty_pool_hour_datas() {
        let empty = r#"{"_meta":{"block":{"number":1},"deployment":"Qm"},"poolHourDatas":[]}"#;
        let page: PoolHourPageData = serde_json::from_str(empty).expect("empty list");
        assert!(page.pool_hour_datas.is_empty());
    }
}
