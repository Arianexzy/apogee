use std::path::Path;

use clap::Subcommand;
use eyre::Result;

use crate::chains::ChainName;
use crate::learn::store::LearnStore;
use crate::learn::types::{ClosedRecord, OpenedRecord, TradeEvent};
use crate::learn::validate::run_validate;
use crate::screening::DEFAULT_POLICY_PATH;

#[derive(Debug, Subcommand)]
pub enum LearnCommands {
    /// List closed trades recorded by Learn.
    List {
        /// Also include open events (default shows closed trades only).
        #[arg(long)]
        all: bool,
        /// Emit JSON instead of a text table.
        ///
        /// Always a JSON array of tagged `TradeEvent` objects (`"event":
        /// "opened" | "closed"`). Without `--all`, only closed events.
        #[arg(long)]
        json: bool,
    },
    /// Retrospective net-edge vs APR ranking check on Base or Bnb history (read-only).
    ///
    /// Walks a fixed ±5% reference range through a later 24h window and reports
    /// Spearman correlation of net-edge and gross APR against that outcome.
    /// Edge gates are disabled for the candidate screen (R12 integrity). No
    /// wallet, signing, or position is used.
    Validate {
        /// Screening policy for junk floors (edge gates ignored). Default: shipped policy.
        #[arg(long, default_value = DEFAULT_POLICY_PATH)]
        policy: String,
        /// Chain to validate against. Default: Base. Bnb also supported.
        #[arg(long, value_enum, default_value_t = ChainName::Base)]
        chain: ChainName,
        /// Emit JSON report on stdout.
        #[arg(long)]
        json: bool,
    },
}

impl LearnCommands {
    pub async fn handle(self) -> Result<()> {
        match self {
            Self::List { all, json } => {
                let store = LearnStore::from_env_or_default();
                let events = list_events_for_flags(&store, all)?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&events)?);
                } else {
                    print_text_list(
                        store.path(),
                        if all {
                            "No trades recorded"
                        } else {
                            "No closed trades recorded"
                        },
                        &events,
                    );
                }
                Ok(())
            }
            Self::Validate {
                policy,
                chain,
                json,
            } => {
                run_validate(&policy, json, chain).await?;
                Ok(())
            }
        }
    }
}

/// Builds the event list for `learn list` flags (shared with tests).
fn list_events_for_flags(store: &LearnStore, all: bool) -> Result<Vec<TradeEvent>> {
    if all {
        store.list_events()
    } else {
        Ok(store
            .list_closed()?
            .into_iter()
            .map(TradeEvent::Closed)
            .collect())
    }
}

fn print_text_list(path: &Path, empty_message: &str, events: &[TradeEvent]) {
    println!("Learn ledger: {}", path.display());
    if events.is_empty() {
        println!("{empty_message}");
    } else {
        for event in events {
            println!("{}", format_event(event));
        }
    }
}

fn format_event(event: &TradeEvent) -> String {
    match event {
        TradeEvent::Opened(record) => format!("opened  {}", format_opened(record)),
        TradeEvent::Closed(record) => format!("closed  {}", format_closed(record)),
    }
}

fn format_opened(record: &OpenedRecord) -> String {
    format!(
        "{} chain={} token_id={} liq={} amount0={} amount1={} tx={} source={}",
        record.trade_id,
        record.chain,
        record.token_id,
        record.liquidity,
        record.amount0,
        record.amount1,
        record.tx_hash,
        record.source
    )
}

fn format_closed(record: &ClosedRecord) -> String {
    format!(
        "{} chain={} token_id={} collected0={} collected1={} close_tx={} swap_tx={}",
        record.trade_id,
        record.chain,
        record.token_id,
        record.collected_amount0,
        record.collected_amount1,
        record.close_tx_hash,
        record.swap_tx_hash.as_deref().unwrap_or("-")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learn::types::trade_id;
    use clap::Parser;

    use crate::cli::app::Cli;

    fn sample_opened() -> OpenedRecord {
        OpenedRecord {
            trade_id: trade_id("base", "1"),
            chain: "base".to_string(),
            pool: None,
            token0: "0xa".to_string(),
            token1: "0xb".to_string(),
            fee_tier: Some(500),
            token_id: "1".to_string(),
            liquidity: "10".to_string(),
            amount0: "1".to_string(),
            amount1: "2".to_string(),
            price_lower: None,
            price_upper: None,
            tx_hash: "0xopen".to_string(),
            source: "manual".to_string(),
            at: "2026-07-28T00:00:00Z".to_string(),
        }
    }

    fn sample_closed() -> ClosedRecord {
        ClosedRecord {
            trade_id: trade_id("base", "1"),
            chain: "base".to_string(),
            token_id: "1".to_string(),
            at: "2026-07-28T01:00:00Z".to_string(),
            close_tx_hash: "0xclose".to_string(),
            swap_tx_hash: None,
            collected_amount0: "1".to_string(),
            collected_amount1: "2".to_string(),
            outcome_note: None,
        }
    }

    #[test]
    fn list_events_default_is_closed_trade_events_with_tags() {
        let dir = tempfile::tempdir().unwrap();
        let store = LearnStore::new(dir.path().join("trades.jsonl"));
        store.record_opened(&sample_opened()).unwrap();
        store.record_closed(&sample_closed()).unwrap();

        let events = list_events_for_flags(&store, false).unwrap();
        assert_eq!(events.len(), 1);
        let json = serde_json::to_string_pretty(&events).unwrap();
        // pretty JSON inserts a space after ':'
        assert!(json.contains("\"event\": \"closed\"") || json.contains("\"event\":\"closed\""));
        assert!(!json.contains("\"event\": \"opened\"") && !json.contains("\"event\":\"opened\""));
    }

    #[test]
    fn list_events_all_includes_opened_and_closed_tags() {
        let dir = tempfile::tempdir().unwrap();
        let store = LearnStore::new(dir.path().join("trades.jsonl"));
        store.record_opened(&sample_opened()).unwrap();
        store.record_closed(&sample_closed()).unwrap();

        let events = list_events_for_flags(&store, true).unwrap();
        assert_eq!(events.len(), 2);
        let json = serde_json::to_string_pretty(&events).unwrap();
        assert!(json.contains("\"event\": \"opened\"") || json.contains("\"event\":\"opened\""));
        assert!(json.contains("\"event\": \"closed\"") || json.contains("\"event\":\"closed\""));
    }

    #[test]
    fn validate_subcommand_parses() {
        let cli = Cli::try_parse_from(["apogee", "learn", "validate"]).expect("parse");
        match cli.command {
            crate::cli::app::Commands::Learn(LearnCommands::Validate {
                policy,
                chain,
                json,
            }) => {
                assert_eq!(policy, DEFAULT_POLICY_PATH);
                assert_eq!(chain, ChainName::Base, "default chain should be Base");
                assert!(!json);
            }
            _ => panic!("expected learn validate"),
        }
        let cli = Cli::try_parse_from([
            "apogee",
            "learn",
            "validate",
            "--json",
            "--policy",
            "configs/screening/default.toml",
        ])
        .expect("parse");
        match cli.command {
            crate::cli::app::Commands::Learn(LearnCommands::Validate { json, .. }) => {
                assert!(json);
            }
            _ => panic!("expected learn validate"),
        }
    }

    #[test]
    fn validate_subcommand_accepts_chain_bnb() {
        let cli = Cli::try_parse_from([
            "apogee",
            "learn",
            "validate",
            "--chain",
            "bnb",
            "--json",
        ])
        .expect("parse");
        match cli.command {
            crate::cli::app::Commands::Learn(LearnCommands::Validate { chain, json, .. }) => {
                assert_eq!(chain, ChainName::Bnb);
                assert!(json);
            }
            _ => panic!("expected learn validate"),
        }
    }

    #[test]
    fn validate_subcommand_rejects_unknown_chain() {
        // "polygon" parses as ChainName::Polygon (it's a valid enum variant) but
        // Polygon is not currently supported by validate at runtime — see
        // `resolve_rpc_head_for_chain`. Truly unknown names are rejected at parse time.
        assert!(Cli::try_parse_from(["apogee", "learn", "validate", "--chain", "solana"]).is_err());
    }
}
