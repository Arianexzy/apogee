//! Strategy implementations for Uniswap V3 Liquidity Management.
//!
//! This module contains specific algorithmic policies ("Strategies") that determine
//! when to modify, close, or rebalance positions.
//!
//! The logic here adheres to the **Strategy Pattern**:
//! - The **Controller** provides the mechanism (Chain access, PositionManager).
//! - The **Strategy** provides the policy (Decision making loop).
//!
//! All strategies are implemented as stateless structs with an async `execute` method.pub mod dynamic;
pub mod dynamic;
pub mod static_active;
pub mod static_inactive;
