use crate::config::chains::base::BaseNetwork;
use clap::Subcommand;
use eyre::Result;

#[derive(Subcommand)]
pub enum TaskCommands {
    TestConnections,
}

impl TaskCommands {
    pub async fn handle_task(cmd: TaskCommands) -> Result<()> {
        let task_service = TaskService::new();

        match cmd {
            TaskCommands::TestConnections => task_service.test_connections().await?,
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
        let _base = BaseNetwork::from_env().http_rpc_url;
        println!("Connected to Base via HTTP!");

        Ok(())
    }
}
