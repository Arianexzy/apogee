use crate::chains::base::dex::uniswap_v2;
use crate::config::base_http_provider;
use clap::Subcommand;
use eyre::Result;

#[derive(Subcommand)]
pub enum TaskCommands {
    TestConnections,
    ArbTest,
}

impl TaskCommands {
    pub async fn handle_task(cmd: TaskCommands) -> Result<()> {
        let task_service = TaskService::new();

        match cmd {
            TaskCommands::TestConnections => task_service.test_connections().await?,
            TaskCommands::ArbTest => task_service.arb_test().await?,
        };

        Ok(())
    }
}

pub struct TaskService {}

impl TaskService {
    pub fn new() -> Self {
        Self {}
    }

    pub async fn test_connections(&self) -> Result<()> {
        let _base = base_http_provider();
        println!("Connected to Base via HTTP!");

        Ok(())
    }

    pub async fn arb_test(&self) -> Result<()> {
        uniswap_v2::arb_test().await?;
        Ok(())
    }
}
