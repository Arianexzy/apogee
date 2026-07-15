//! Automated policies for monitoring and managing existing Uniswap V3 positions.
//!
//! Each module keeps its market decision function separate from its asynchronous
//! runner so boundary behavior can be unit-tested without RPCs or funded wallets.
//! The runners share several operational rules:
//!
//! - prices and ticks always use Uniswap's token1-per-token0 convention;
//! - exactly one asset must be classified as volatile;
//! - pool reads use bounded retries and writes wait for confirmed receipts;
//! - transaction sequences are not atomic and are never blindly resubmitted;
//! - `Ctrl-C` stops monitoring without closing the current NFT.
//!
//! Choose [`static_active`] for a time-limited position with halfway exit tightening,
//! [`static_inactive`] for a depth-gated drawdown/rebound lifecycle, and [`dynamic`]
//! when favorable expansion should mint a new same-width range instead of exiting.

pub mod dynamic;
pub mod static_active;
pub mod static_inactive;
