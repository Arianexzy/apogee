use std::cell::RefCell;
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

use eyre::{Context, Result};

use crate::learn::types::{ClosedRecord, OpenedRecord, TradeEvent};

/// Default ledger path, relative to the current working directory.
pub const DEFAULT_LEARN_PATH: &str = "data/trades.jsonl";

/// Environment variable overriding the ledger path.
pub const LEARN_PATH_ENV: &str = "APOGEE_LEARN_PATH";

/// Environment variable enabling strict learn recording (KTD5): when set to
/// `1`, a failed learn write is remembered so the CLI can exit non-zero
/// **after** reporting capital success.
pub const STRICT_ENV: &str = "APOGEE_LEARN_STRICT";

thread_local! {
    /// Pending STRICT failure message for the current task, consumed by CLI
    /// after capital success is printed.
    static PENDING_STRICT_FAILURE: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Outcome of a Learn write. Never used as the capital-path `Result`.
#[derive(Debug)]
pub enum LearnWriteOutcome {
    /// Event was appended successfully.
    Recorded,
    /// Write failed; capital path is unaffected. `strict` is true when
    /// `APOGEE_LEARN_STRICT=1`.
    Failed { strict: bool, error: eyre::Error },
}

impl LearnWriteOutcome {
    /// Returns true when a STRICT failure was recorded.
    #[must_use]
    pub fn is_strict_failure(&self) -> bool {
        matches!(self, Self::Failed { strict: true, .. })
    }
}

fn strict_from_env() -> bool {
    std::env::var(STRICT_ENV).as_deref() == Ok("1")
}

/// Records a trade event without endangering the capital path (KTD5).
///
/// Failures are always logged. When `APOGEE_LEARN_STRICT=1`, the failure is
/// also stashed for [`take_strict_failure`] so the CLI can exit non-zero after
/// printing capital success.
pub fn record_best_effort(event: &TradeEvent) -> LearnWriteOutcome {
    match LearnStore::from_env_or_default().record(event) {
        Ok(()) => LearnWriteOutcome::Recorded,
        Err(error) => handle_record_error(error, strict_from_env()),
    }
}

/// Records an opened event after a successful mint (testable capital-side seam).
pub fn record_open_after_success(record: OpenedRecord) -> LearnWriteOutcome {
    record_best_effort(&TradeEvent::Opened(record))
}

/// Records a closed event after a successful close (testable capital-side seam).
pub fn record_close_after_success(record: ClosedRecord) -> LearnWriteOutcome {
    record_best_effort(&TradeEvent::Closed(record))
}

fn handle_record_error(error: eyre::Error, strict: bool) -> LearnWriteOutcome {
    if strict {
        tracing::error!(
            %error,
            "learn record failed and APOGEE_LEARN_STRICT=1; trade result unaffected"
        );
        note_strict_failure(&error);
    } else {
        tracing::error!(%error, "learn record failed; trade result unaffected");
    }
    LearnWriteOutcome::Failed { strict, error }
}

/// Stashes a STRICT failure message for later CLI consumption.
pub fn note_strict_failure(error: &eyre::Error) {
    let message = format!("{error:#}");
    PENDING_STRICT_FAILURE.with(|cell| {
        *cell.borrow_mut() = Some(message);
    });
}

/// Takes and clears any pending STRICT learn failure for this task.
#[must_use]
pub fn take_strict_failure() -> Option<String> {
    PENDING_STRICT_FAILURE.with(|cell| cell.borrow_mut().take())
}

/// Clears any pending STRICT failure (tests).
#[cfg(test)]
pub fn clear_strict_failure() {
    let _ = take_strict_failure();
}

/// Append-only JSONL ledger for trade open/close events.
pub struct LearnStore {
    path: PathBuf,
}

impl LearnStore {
    /// Resolves the ledger path from `APOGEE_LEARN_PATH`, falling back to
    /// `data/trades.jsonl` relative to the current working directory.
    pub fn from_env_or_default() -> Self {
        let path = std::env::var_os(LEARN_PATH_ENV)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(DEFAULT_LEARN_PATH));
        Self::new(path)
    }

    /// Creates a store writing to `path`.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Path of the underlying JSONL ledger file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Appends one event as a single JSON line, creating the parent
    /// directory and the file if needed.
    pub fn record(&self, event: &TradeEvent) -> Result<()> {
        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).wrap_err_with(|| {
                format!(
                    "failed to create learn ledger directory {}",
                    parent.display()
                )
            })?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .wrap_err_with(|| format!("failed to open learn ledger {}", self.path.display()))?;
        let line = serde_json::to_string(event).wrap_err("failed to serialize trade event")?;
        writeln!(file, "{line}")
            .wrap_err_with(|| format!("failed to append to learn ledger {}", self.path.display()))
    }

    /// Appends an `opened` event.
    pub fn record_opened(&self, record: &OpenedRecord) -> Result<()> {
        self.record(&TradeEvent::Opened(record.clone()))
    }

    /// Appends a `closed` event.
    pub fn record_closed(&self, record: &ClosedRecord) -> Result<()> {
        self.record(&TradeEvent::Closed(record.clone()))
    }

    /// Lists all recorded `closed` events in append order.
    pub fn list_closed(&self) -> Result<Vec<ClosedRecord>> {
        let records = self
            .list_events()?
            .into_iter()
            .filter_map(|event| match event {
                TradeEvent::Closed(record) => Some(record),
                TradeEvent::Opened(_) => None,
            })
            .collect();
        Ok(records)
    }

    /// Lists all recorded events in append order.
    pub fn list_events(&self) -> Result<Vec<TradeEvent>> {
        let file = match std::fs::File::open(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => {
                return Err(error).wrap_err_with(|| {
                    format!("failed to open learn ledger {}", self.path.display())
                });
            }
        };
        let mut events = Vec::new();
        for (index, line) in BufReader::new(file).lines().enumerate() {
            let line_number = index + 1;
            let line = line.wrap_err_with(|| {
                format!(
                    "failed to read line {line_number} of learn ledger {}",
                    self.path.display()
                )
            })?;
            if line.trim().is_empty() {
                continue;
            }
            let event = serde_json::from_str(&line).wrap_err_with(|| {
                format!(
                    "corrupt JSON on line {line_number} of learn ledger {}",
                    self.path.display()
                )
            })?;
            events.push(event);
        }
        Ok(events)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;
    use std::sync::{Mutex, OnceLock};

    use super::*;
    use crate::learn::types::{ClosedRecord, OpenedRecord, TradeEvent, trade_id};

    /// Serializes env-mutating tests so parallel cargo test workers do not
    /// race on `APOGEE_LEARN_PATH` / `APOGEE_LEARN_STRICT`.
    fn env_lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| Mutex::new(()))
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn sample_opened() -> OpenedRecord {
        OpenedRecord {
            trade_id: trade_id("base", "123"),
            chain: "base".to_string(),
            pool: Some("0xpool".to_string()),
            token0: "WETH".to_string(),
            token1: "USDC".to_string(),
            fee_tier: Some(500),
            token_id: "123".to_string(),
            liquidity: "1000000".to_string(),
            amount0: "1000000000000000".to_string(),
            amount1: "3000000".to_string(),
            price_lower: Some(2500.0),
            price_upper: Some(3500.0),
            tx_hash: "0xopen".to_string(),
            source: "manual".to_string(),
            at: "2026-07-28T00:00:00Z".to_string(),
        }
    }

    fn sample_closed() -> ClosedRecord {
        ClosedRecord {
            trade_id: trade_id("base", "123"),
            chain: "base".to_string(),
            token_id: "123".to_string(),
            at: "2026-07-28T01:00:00Z".to_string(),
            close_tx_hash: "0xclose".to_string(),
            swap_tx_hash: Some("0xswap".to_string()),
            collected_amount0: "1005000000000000".to_string(),
            collected_amount1: "3015000".to_string(),
            outcome_note: Some("fees included".to_string()),
        }
    }

    #[test]
    fn appends_open_then_close_and_lists_closed_with_outcome() {
        let dir = tempfile::tempdir().unwrap();
        let store = LearnStore::new(dir.path().join("trades.jsonl"));

        store.record_opened(&sample_opened()).unwrap();
        store.record_closed(&sample_closed()).unwrap();

        let closed = store.list_closed().unwrap();
        assert_eq!(closed.len(), 1);
        let record = &closed[0];
        assert_eq!(record.trade_id, "base:123");
        assert_eq!(record.chain, "base");
        assert_eq!(record.token_id, "123");
        assert_eq!(record.close_tx_hash, "0xclose");
        assert_eq!(record.swap_tx_hash.as_deref(), Some("0xswap"));
        assert_eq!(record.collected_amount0, "1005000000000000");
        assert_eq!(record.collected_amount1, "3015000");
        assert_eq!(record.outcome_note.as_deref(), Some("fees included"));

        let events = store.list_events().unwrap();
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn missing_file_returns_empty_list() {
        let dir = tempfile::tempdir().unwrap();
        let store = LearnStore::new(dir.path().join("does-not-exist.jsonl"));

        assert!(store.list_closed().unwrap().is_empty());
        assert!(store.list_events().unwrap().is_empty());
    }

    #[test]
    fn corrupt_line_errors_with_line_number() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("trades.jsonl");
        let store = LearnStore::new(&path);

        store.record_opened(&sample_opened()).unwrap();
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        writeln!(file, "this is not json").unwrap();

        let err = store.list_closed().unwrap_err();
        let message = format!("{err:#}");
        assert!(
            message.contains("line 2"),
            "error should mention line 2, got: {message}"
        );
    }

    #[test]
    fn handle_record_error_marks_strict_failure() {
        clear_strict_failure();
        let outcome = handle_record_error(eyre::eyre!("boom"), true);
        assert!(outcome.is_strict_failure());
        let pending = take_strict_failure().expect("strict failure should be pending");
        assert!(pending.contains("boom"), "got: {pending}");
    }

    #[test]
    fn handle_record_error_swallows_error_when_not_strict() {
        clear_strict_failure();
        let outcome = handle_record_error(eyre::eyre!("boom"), false);
        assert!(matches!(
            outcome,
            LearnWriteOutcome::Failed { strict: false, .. }
        ));
        assert!(take_strict_failure().is_none());
    }

    #[test]
    fn record_open_after_success_appends_to_temp_ledger() {
        let _guard = env_lock();
        clear_strict_failure();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("trades.jsonl");
        // SAFETY: env_lock serializes env mutation across tests in this module.
        unsafe {
            std::env::set_var(LEARN_PATH_ENV, &path);
            std::env::remove_var(STRICT_ENV);
        }
        let outcome = record_open_after_success(sample_opened());
        assert!(matches!(outcome, LearnWriteOutcome::Recorded));
        let store = LearnStore::new(&path);
        assert_eq!(store.list_events().unwrap().len(), 1);
        unsafe {
            std::env::remove_var(LEARN_PATH_ENV);
        }
    }

    #[test]
    fn record_open_fail_open_when_path_unwritable() {
        let _guard = env_lock();
        clear_strict_failure();
        let dir = tempfile::tempdir().unwrap();
        // Point at a path whose parent is a file, so create_dir_all / open fails.
        let blocker = dir.path().join("not-a-dir");
        std::fs::write(&blocker, b"x").unwrap();
        let bad = blocker.join("trades.jsonl");
        unsafe {
            std::env::set_var(LEARN_PATH_ENV, &bad);
            std::env::remove_var(STRICT_ENV);
        }
        let outcome = record_open_after_success(sample_opened());
        assert!(matches!(
            outcome,
            LearnWriteOutcome::Failed { strict: false, .. }
        ));
        assert!(take_strict_failure().is_none());
        unsafe {
            std::env::remove_var(LEARN_PATH_ENV);
        }
    }

    #[test]
    fn record_open_strict_failure_stashes_for_cli() {
        let _guard = env_lock();
        clear_strict_failure();
        let dir = tempfile::tempdir().unwrap();
        let blocker = dir.path().join("not-a-dir");
        std::fs::write(&blocker, b"x").unwrap();
        let bad = blocker.join("trades.jsonl");
        unsafe {
            std::env::set_var(LEARN_PATH_ENV, &bad);
            std::env::set_var(STRICT_ENV, "1");
        }
        let outcome = record_open_after_success(sample_opened());
        assert!(outcome.is_strict_failure());
        let pending = take_strict_failure().expect("strict pending");
        assert!(!pending.is_empty());
        unsafe {
            std::env::remove_var(LEARN_PATH_ENV);
            std::env::remove_var(STRICT_ENV);
        }
    }

    #[test]
    fn trade_event_opened_json_line_roundtrips() {
        let event = TradeEvent::Opened(sample_opened());
        let line = serde_json::to_string(&event).unwrap();
        assert!(line.contains("\"event\":\"opened\""));

        let parsed: TradeEvent = serde_json::from_str(&line).unwrap();
        assert_eq!(parsed, event);
    }
}
