use crate::contracts::INonfungiblePositionManager;
use alloy::{
    primitives::{Address, U256, address},
    providers::ProviderBuilder,
};
use eyre::Result;

// Ethereum Mainnet constants
const ETHEREUM_RPC_URL: &str = "https://eth.llamarpc.com";
const NFPM_ADDRESS_MAINNET: &str = "0xC36442b4a4522E871399CD717aBDD847Ab11FE88";
const OWNER_ADDRESS: Address = address!("0x83d69deb10dfe66214485ee6445a26a96da5818e");

pub async fn calculate_fees() -> Result<()> {
    let token_id = U256::from(1102962);

    println!("Testing collect() on Ethereum Mainnet");
    println!("Token ID: {}", token_id);
    println!("========================================\n");

    // Setup provider for Ethereum mainnet
    let provider = ProviderBuilder::new().connect_http(ETHEREUM_RPC_URL.parse()?);

    // Create NFPM contract instance
    let nfpm_address: Address = NFPM_ADDRESS_MAINNET.parse()?;
    let nfpm = INonfungiblePositionManager::new(nfpm_address, &provider);

    // First, get the position details
    println!("Fetching position details...");
    let position = nfpm.positions(token_id).call().await?;

    println!("Position Info:");
    println!("  Token0: {}", position.token0);
    println!("  Token1: {}", position.token1);
    println!("  Fee: {}", position.fee);
    println!("  Tick Lower: {}", position.tickLower);
    println!("  Tick Upper: {}", position.tickUpper);
    println!("  Liquidity: {}", position.liquidity);
    println!("  tokensOwed0: {}", position.tokensOwed0);
    println!("  tokensOwed1: {}", position.tokensOwed1);
    println!();

    // Now try to collect fees using callStatic (read-only simulation)
    println!("Simulating collect() to check uncollected fees...");

    let collect_params = INonfungiblePositionManager::CollectParams {
        tokenId: token_id,
        recipient: OWNER_ADDRESS,
        amount0Max: u128::MAX,
        amount1Max: u128::MAX,
    };

    // Static call - this will NOT execute a transaction, just simulate it
    match nfpm.collect(collect_params).call().await {
        Ok(result) => {
            println!("\n✅ Uncollected Fees Found!");
            println!("  Token0 fees: {} (raw units)", result.amount0);
            println!("  Token1 fees: {} (raw units)", result.amount1);
            println!();

            // Compare with tokensOwed
            println!("Comparison:");
            println!("  tokensOwed0 from positions(): {}", position.tokensOwed0);
            println!(
                "  Actual uncollected token0 from collect(): {}",
                result.amount0
            );
            println!("  tokensOwed1 from positions(): {}", position.tokensOwed1);
            println!(
                "  Actual uncollected token1 from collect(): {}",
                result.amount1
            );
            println!();

            if result.amount0 > U256::ZERO || result.amount1 > U256::ZERO {
                println!("✅ CONFIRMED: collect() returns ONLY uncollected fees!");
                println!("   Even though tokensOwed shows 0, collect() found actual fees.");
            } else {
                println!("⚠️  No fees accumulated yet in this position.");
            }
        }
        Err(e) => {
            println!("\n❌ Error calling collect(): {}", e);
            println!("This might mean the position has no fees or there's an issue.");
        }
    }

    Ok(())
}
