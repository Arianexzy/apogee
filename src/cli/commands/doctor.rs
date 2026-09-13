use std::env;

use alloy::providers::Provider;
use clap::Args;
use eyre::Result;

use crate::chains::{Chain, ChainName, SupportedChain, validate_provider_chain};

#[derive(Debug, Args)]
pub struct DoctorArgs {
    #[arg(long, value_enum)]
    chain: Option<ChainName>,
}

impl DoctorArgs {
    pub async fn handle(self) -> Result<()> {
        if let Some(chain) = self.chain {
            return check_named_chain(chain).await;
        }

        let configured = [
            ChainName::Arbitrum,
            ChainName::Base,
            ChainName::Bnb,
            ChainName::Ethereum,
            ChainName::Polygon,
        ]
        .into_iter()
        .filter(|chain| env::var(chain.rpc_env()).is_ok())
        .collect::<Vec<_>>();
        if configured.is_empty() {
            eyre::bail!("no supported HTTP RPC URLs are configured");
        }
        for chain in configured {
            check_named_chain(chain).await?;
        }
        Ok(())
    }
}

async fn check_named_chain(name: ChainName) -> Result<()> {
    match SupportedChain::from_name(name)? {
        SupportedChain::Arbitrum(chain) => check_chain(chain).await,
        SupportedChain::Base(chain) => check_chain(chain).await,
        SupportedChain::Bnb(chain) => check_chain(chain).await,
        SupportedChain::Ethereum(chain) => check_chain(chain).await,
        SupportedChain::Polygon(chain) => check_chain(chain).await,
    }
}

async fn check_chain<C: Chain>(chain: C) -> Result<()> {
    let provider = chain.clone().http_provider();
    validate_provider_chain(&chain, &provider).await?;
    let block = provider.get_block_number().await?;
    println!("{}: connected at block {block}", chain.metadata().name);
    Ok(())
}
