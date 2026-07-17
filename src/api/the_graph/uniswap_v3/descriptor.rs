//! Chain → Uniswap V3 Subgraph source configuration.
//!
//! Subgraph IDs live here (not on [`crate::chains::ChainMetadata`]) so external
//! index sources can change independently of immutable chain addresses.

use std::env;

use eyre::Result;

use crate::{
    api::the_graph::constants::{
        BASE_MAX_INDEX_LAG_BLOCKS, BASE_SUBGRAPH_ID_ENV, DEFAULT_BASE_UNISWAP_V3_SUBGRAPH_ID,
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
/// For Base, an optional non-empty `BASE_UNISWAP_V3_SUBGRAPH_ID` overrides the
/// compiled default. Chains without a verified descriptor return an error.
///
/// # Errors
///
/// Returns an error when no screener source is configured for `chain`.
pub fn uniswap_v3_descriptor(chain: ChainName) -> Result<SubgraphDescriptor> {
    let base_override = env::var(BASE_SUBGRAPH_ID_ENV)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    uniswap_v3_descriptor_with_override(chain, base_override.as_deref())
}

/// Resolve a descriptor using an explicit Base Subgraph id override.
///
/// Prefer [`uniswap_v3_descriptor`] at runtime. This pure entry point is used by
/// unit tests and by the env-backed loader.
///
/// `base_subgraph_id_override` is applied only for [`ChainName::Base`]. Blank or
/// whitespace-only values fall back to the compiled default.
///
/// # Errors
///
/// Returns an error when no screener source is configured for `chain`.
pub fn uniswap_v3_descriptor_with_override(
    chain: ChainName,
    base_subgraph_id_override: Option<&str>,
) -> Result<SubgraphDescriptor> {
    match chain {
        ChainName::Base => {
            let subgraph_id = base_subgraph_id_override
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .unwrap_or(DEFAULT_BASE_UNISWAP_V3_SUBGRAPH_ID)
                .to_string();
            Ok(SubgraphDescriptor {
                chain: ChainName::Base,
                protocol: DexProtocol::UniswapV3,
                subgraph_id,
                max_index_lag_blocks: BASE_MAX_INDEX_LAG_BLOCKS,
            })
        }
        other => eyre::bail!("no Uniswap V3 screener source configured for chain {other}"),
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
    fn explicit_base_subgraph_id_overrides_default() {
        let descriptor =
            uniswap_v3_descriptor_with_override(ChainName::Base, Some("custom-subgraph-id"))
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
        let error = uniswap_v3_descriptor_with_override(ChainName::Ethereum, None)
            .expect_err("ethereum has no descriptor");
        let message = format!("{error:#}");
        assert!(
            message.contains("ethereum") && message.contains("screener source configured"),
            "unexpected error: {message}"
        );
    }
}
