//! Learn stage of the Select → Operate → Learn fee-harvest loop.
//!
//! This module is the product's outcome memory: an append-only JSONL ledger of
//! trade open/close events. Records are written after successful on-chain
//! operations and can be listed later for comparison, without scraping logs.
//! The ledger defaults to `data/trades.jsonl` relative to the current working
//! directory and can be overridden with the `APOGEE_LEARN_PATH` environment
//! variable. Writes are append-only and assume a single operator — there is no
//! multi-writer coordination.
//!
//! Capital-path writes use [`record_best_effort`]: a ledger failure never
//! fails the on-chain result. With `APOGEE_LEARN_STRICT=1`, the CLI may exit
//! non-zero after printing success (see [`take_strict_failure`]).
//!
//! Retrospective net-edge validation lives in [`validate`] (`apogee learn validate`).

pub mod store;
pub mod types;
pub mod validate;

pub use store::{
    LearnWriteOutcome, record_best_effort, record_close_after_success, record_open_after_success,
    take_strict_failure,
};
pub use types::{ClosedRecord, OpenedRecord, TradeEvent};
pub use validate::{
    VALIDATE_ENRICHMENT_CAP, VALIDATE_MIN_POOLS, ValidateReport, ValidateVerdict,
    validation_screening_policy, walk_reference_position,
};
