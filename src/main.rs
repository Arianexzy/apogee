use eyre::Result;

mod api;
mod cli;
mod config;
mod contracts;
mod dex;
mod utils;

// #[tokio::main]
// async fn main() -> Result<()> {
//     config::load_env();
//     cli::run().await?;
//     loop {}
// }

#[tokio::main]
async fn main() -> Result<()> {
    config::load_env();

    // Run CLI, but don’t bail out if it just prints help
    // if let Err(e) = cli::run().await {
    //     eprintln!("CLI exited with error: {e:?}");
    // }

    let mut x = 0;
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(10)).await;
        x += 1;
        println!("Sleeping.. {x} times");
    }
}
