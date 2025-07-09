use crate::chains::{base::base_provider, blast::blast_provider, ethereum::ethereum_provider};
use clap::Subcommand;
use eyre::Result;

#[derive(Subcommand)]
pub enum TaskCommands {
    TestConnections,
}

impl TaskCommands {
    pub async fn handle_task(cmd: TaskCommands) -> Result<()> {
        let task_manager = TaskManager::new();

        match cmd {
            TaskCommands::TestConnections => task_manager.test_connections().await?,
        };

        Ok(())
    }
}

pub struct TaskManager {}

impl TaskManager {
    pub fn new() -> Self {
        Self {}
    }

    pub async fn test_connections(&self) -> Result<()> {
        let _base = base_provider();
        println!("Connected to Base!");

        let _blast = blast_provider();
        println!("Connected to Blast!");

        let _ethereum = ethereum_provider();
        println!("Connected to Ethereum");

        Ok(())
    }
}
