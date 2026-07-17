use std::env;

use eyre::Result;

use crate::{chains::ChainName, screening::DexProtocol};

/// Default Base Uniswap V3 Subgraph ID on The Graph Network.
pub const DEFAULT_BASE_UNISWAP_V3_SUBGRAPH_ID: &str =
    "43Hwfi3dJSoGpyas9VwNoDAv55yjgGrPpNSmbQZArzMG";

const BASE_MAX_INDEX_LAG_BLOCKS: u64 = 300;
const BASE_SUBGRAPH_ID_ENV: &str = "BASE_UNISWAP_V3_SUBGRAPH_ID";

/// Compiled descriptor for a chain's Uniswap V3 Subgraph source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubgraphDescriptor {
    pub chain: ChainName,
    pub protocol: DexProtocol,
    pub subgraph_id: String,
    pub max_index_lag_blocks: u64,
}

/// Resolve the Uniswap V3 Subgraph descriptor for `chain`.
///
/// Reads optional `BASE_UNISWAP_V3_SUBGRAPH_ID` for Base. Other chains are not
/// configured until their descriptors are verified and added.
pub fn uniswap_v3_descriptor(chain: ChainName) -> Result<SubgraphDescriptor> {
    let base_override = env::var(BASE_SUBGRAPH_ID_ENV)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    uniswap_v3_descriptor_with_override(chain, base_override.as_deref())
}

/// Pure descriptor resolution used by tests and by [`uniswap_v3_descriptor`].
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
        assert_eq!(descriptor.max_index_lag_blocks, 300);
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
