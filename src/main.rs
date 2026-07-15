use eyre::Result;

#[tokio::main]
async fn main() -> Result<()> {
    apogee::cli::run().await
}
