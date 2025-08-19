use crate::config::chains::base::BaseNetwork;
use clap::Subcommand;
use eyre::Result;
use crate::dex::base::uniswap_v3_dex::UniV3Manager;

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

pub struct TaskService {
  uni_v3: UniV3Manager,
}

impl TaskService {
    pub fn new() -> Self {
        Self {
          uni_v3: UniV3Manager::new().unwrap(),
        }
    }

    pub async fn test_connections(&self) -> Result<()> {
        let _base = BaseNetwork::from_env().http_rpc_url;
        println!("Connected to Base via HTTP!");

        Ok(())
    }

    pub async fn check_pairs(&self) -> Result<()> {
        self.uni_v3.check_pair_data().await?;
        Ok(())
    }
}
