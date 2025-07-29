use crate::config::base_http_read_provider;
use crate::dex::base;
use clap::Subcommand;
use eyre::Result;

#[derive(Subcommand)]
pub enum TaskCommands {
    TestConnections,
    CheckPairData,
}

impl TaskCommands {
    pub async fn handle_task(cmd: TaskCommands) -> Result<()> {
        let task_service = TaskService::new();

        match cmd {
            TaskCommands::TestConnections => task_service.test_connections().await?,
            TaskCommands::CheckPairData => task_service.check_pairs().await?,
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
        let _base = base_http_read_provider();
        println!("Connected to Base via HTTP!");

        Ok(())
    }

    pub async fn check_pairs(&self) -> Result<()> {
        base::uniswap_v3_dex::check_pair_data().await?;
        Ok(())
    }
}
