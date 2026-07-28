//! Chain → Uniswap V3 Subgraph source configuration.
//!
//! Subgraph IDs live here (not on [`crate::chains::ChainMetadata`]) so external
//! index sources can change independently of immutable chain addresses.

use std::env;

use eyre::Result;

use crate::{
    api::the_graph::constants::{
        ARBITRUM_MAX_INDEX_LAG_BLOCKS, ARBITRUM_SUBGRAPH_ID_ENV, BASE_MAX_INDEX_LAG_BLOCKS,
        BASE_SUBGRAPH_ID_ENV, BNB_MAX_INDEX_LAG_BLOCKS, BNB_SUBGRAPH_ID_ENV,
        DEFAULT_ARBITRUM_UNISWAP_V3_SUBGRAPH_ID, DEFAULT_BASE_UNISWAP_V3_SUBGRAPH_ID,
        DEFAULT_BNB_UNISWAP_V3_SUBGRAPH_ID, DEFAULT_ETHEREUM_UNISWAP_V3_SUBGRAPH_ID,
        ETHEREUM_MAX_INDEX_LAG_BLOCKS, ETHEREUM_SUBGRAPH_ID_ENV,
    },
    chains::ChainName,
    screening::DexProtocol,
};

/// Resolved Uniswap V3 Subgraph endpoint for a single chain.
///
/// Contains everything needed to query that chain's canonical V3 Subgraph and
/// enforce index lag against an RPC head (lag check is applied by the discovery
/// service, not this module).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubgraphDescriptor {
    /// Chain this Subgraph indexes.
    pub chain: ChainName,
    /// Always [`DexProtocol::UniswapV3`] for this adapter.
    pub protocol: DexProtocol,
    /// The Graph Network subgraph id (path segment under the gateway URL).
    pub subgraph_id: String,
    /// Maximum allowed RPC head − indexed block distance, in chain blocks.
    pub max_index_lag_blocks: u64,
}

/// Load the Uniswap V3 Subgraph descriptor for `chain` from the registry.
///
/// Optional non-empty env overrides replace the compiled default per chain.
/// Chains without a screener source return an error.
///
/// # Errors
///
/// Returns an error when no screener source is configured for `chain`.
pub fn uniswap_v3_descriptor(chain: ChainName) -> Result<SubgraphDescriptor> {
    let override_id = subgraph_id_env(chain)
        .and_then(|key| env::var(key).ok())
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    uniswap_v3_descriptor_with_override(chain, override_id.as_deref())
}

/// Resolve a descriptor using an explicit Subgraph id override for `chain`.
///
/// Prefer [`uniswap_v3_descriptor`] at runtime. This pure entry point is used by
/// unit tests and by the env-backed loader.
///
/// Blank or whitespace-only overrides fall back to the compiled default.
///
/// # Errors
///
/// Returns an error when no screener source is configured for `chain`.
pub fn uniswap_v3_descriptor_with_override(
    chain: ChainName,
    subgraph_id_override: Option<&str>,
) -> Result<SubgraphDescriptor> {
    let (default_id, max_index_lag_blocks) = match chain {
        ChainName::Base => (
            DEFAULT_BASE_UNISWAP_V3_SUBGRAPH_ID,
            BASE_MAX_INDEX_LAG_BLOCKS,
        ),
        ChainName::Ethereum => (
            DEFAULT_ETHEREUM_UNISWAP_V3_SUBGRAPH_ID,
            ETHEREUM_MAX_INDEX_LAG_BLOCKS,
        ),
        ChainName::Arbitrum => (
            DEFAULT_ARBITRUM_UNISWAP_V3_SUBGRAPH_ID,
            ARBITRUM_MAX_INDEX_LAG_BLOCKS,
        ),
        ChainName::Bnb => (DEFAULT_BNB_UNISWAP_V3_SUBGRAPH_ID, BNB_MAX_INDEX_LAG_BLOCKS),
        other => eyre::bail!("no Uniswap V3 screener source configured for chain {other}"),
    };

    let subgraph_id = subgraph_id_override
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(default_id)
        .to_string();

    Ok(SubgraphDescriptor {
        chain,
        protocol: DexProtocol::UniswapV3,
        subgraph_id,
        max_index_lag_blocks,
    })
}

fn subgraph_id_env(chain: ChainName) -> Option<&'static str> {
    match chain {
        ChainName::Base => Some(BASE_SUBGRAPH_ID_ENV),
        ChainName::Ethereum => Some(ETHEREUM_SUBGRAPH_ID_ENV),
        ChainName::Arbitrum => Some(ARBITRUM_SUBGRAPH_ID_ENV),
        ChainName::Bnb => Some(BNB_SUBGRAPH_ID_ENV),
        ChainName::Polygon => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_resolves_to_default_descriptor() {
        let descriptor =
            uniswap_v3_descriptor_with_override(ChainName::Base, None).expect("base descriptor");
        assert_eq!(descriptor.chain, ChainName::Base);
        assert_eq!(descriptor.protocol, DexProtocol::UniswapV3);
        assert_eq!(descriptor.subgraph_id, DEFAULT_BASE_UNISWAP_V3_SUBGRAPH_ID);
        assert_eq!(descriptor.max_index_lag_blocks, BASE_MAX_INDEX_LAG_BLOCKS);
    }

    #[test]
    fn ethereum_arbitrum_bnb_resolve_defaults() {
        for (chain, id, lag) in [
            (
                ChainName::Ethereum,
                DEFAULT_ETHEREUM_UNISWAP_V3_SUBGRAPH_ID,
                ETHEREUM_MAX_INDEX_LAG_BLOCKS,
            ),
            (
                ChainName::Arbitrum,
                DEFAULT_ARBITRUM_UNISWAP_V3_SUBGRAPH_ID,
                ARBITRUM_MAX_INDEX_LAG_BLOCKS,
            ),
            (
                ChainName::Bnb,
                DEFAULT_BNB_UNISWAP_V3_SUBGRAPH_ID,
                BNB_MAX_INDEX_LAG_BLOCKS,
            ),
        ] {
            let d = uniswap_v3_descriptor_with_override(chain, None).expect("descriptor");
            assert_eq!(d.chain, chain);
            assert_eq!(d.subgraph_id, id);
            assert_eq!(d.max_index_lag_blocks, lag);
        }
    }

    #[test]
    fn explicit_subgraph_id_overrides_default() {
        let descriptor =
            uniswap_v3_descriptor_with_override(ChainName::Ethereum, Some("custom-subgraph-id"))
                .expect("override");
        assert_eq!(descriptor.subgraph_id, "custom-subgraph-id");
    }

    #[test]
    fn blank_override_falls_back_to_default() {
        let descriptor = uniswap_v3_descriptor_with_override(ChainName::Base, Some("  "))
            .expect("blank override");
        assert_eq!(descriptor.subgraph_id, DEFAULT_BASE_UNISWAP_V3_SUBGRAPH_ID);
    }

    #[test]
    fn unsupported_chains_return_source_not_configured_error() {
        let error = uniswap_v3_descriptor_with_override(ChainName::Polygon, None)
            .expect_err("polygon has no descriptor");
        let message = format!("{error:#}");
        assert!(
            message.contains("polygon") && message.contains("screener source configured"),
            "unexpected error: {message}"
        );
    }
}
