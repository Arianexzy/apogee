use crate::chains::base::dex::uniswap_v2;
use crate::config::base_http_provider;
use clap::Subcommand;
use eyre::Result;

#[derive(Subcommand)]
pub enum TaskCommands {
    TestConnections,
    SubscribeToSyncEvents,
}

impl TaskCommands {
    pub async fn handle_task(cmd: TaskCommands) -> Result<()> {
        let task_manager = TaskManager::new();

        match cmd {
            TaskCommands::TestConnections => task_manager.test_connections().await?,
            TaskCommands::SubscribeToSyncEvents => task_manager.subscribe_to_sync_events().await?,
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
        let _base = base_http_provider();
        println!("Connected to Base via HTTP!");

        Ok(())
    }

    pub async fn subscribe_to_sync_events(&self) -> Result<()> {
        uniswap_v2::subscribe_to_sync_events().await?;
        Ok(())
    }
}
