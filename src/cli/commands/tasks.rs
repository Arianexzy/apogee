use crate::chains::{base::base_provider, blast::blast_provider};
use clap::Subcommand;
use eyre::Result;

#[derive(Subcommand)]
pub enum TasksCommands {
    CheckPrice,
}

impl TasksCommands {
    pub async fn handle_task(cmd: TasksCommands) -> Result<()> {
        let task_manager = TaskManager::new()?;

        match cmd {
            TasksCommands::CheckPrice => task_manager.check_price().await?,
        };

        Ok(())
    }
}

pub struct TaskManager {}

impl TaskManager {
    pub fn new() -> Result<Self> {
        Ok(Self {})
    }

    pub async fn check_price(&self) -> Result<()> {
        let _base = base_provider();
        println!("Connected to Base!");
        
        let _blast = blast_provider();
        println!("Connected to Blast!");
        
        Ok(())
    }
}
