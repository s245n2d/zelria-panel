pub mod config;
pub mod game;
pub mod nethernet;
pub mod raknet;

use tracing::info;
use tracing_subscriber::EnvFilter;

use crate::config::ServerConfig;
use crate::game::MinigameManager;
use crate::nethernet::NetherNetDiscoveryServer;
use crate::raknet::RakNetServer;

#[tokio::main]
async fn main() -> std::io::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    info!("==========================================");
    info!("   ZelriaEngine v0.1.0 - Bedrock Core     ");
    info!("   Target Network: Zelria Minigames       ");
    info!("==========================================");

    let config = ServerConfig::load_or_create("zelria.toml");
    let _minigame_mgr = MinigameManager::new();

    let raknet_server = RakNetServer::new(config.clone());
    let nethernet_server = NetherNetDiscoveryServer::new(config);

    tokio::try_join!(raknet_server.run(), nethernet_server.run())?;
    Ok(())
}
