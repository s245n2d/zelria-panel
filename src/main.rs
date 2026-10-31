pub mod config;
pub mod game;
pub mod nethernet;
pub mod protocol;
pub mod raknet;

use std::sync::{Arc, atomic::AtomicU32};
use tracing::info;
use tracing_subscriber::EnvFilter;

use crate::config::ServerConfig;
use crate::game::{WorldManager, spawn_game_loop};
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
    info!("   ZelriaEngine v0.3.0 - Bedrock Core     ");
    info!("   Target Network: Zelria Minigames       ");
    info!("==========================================");

    let config = ServerConfig::load_or_create("zelria.toml");
    let world_mgr = Arc::new(WorldManager::new());
    spawn_game_loop(world_mgr.clone());

    let online_players = Arc::new(AtomicU32::new(0));

    let (raknet_server, ice_socket) =
        RakNetServer::bind(config.clone(), online_players.clone()).await?;
    let nethernet_server =
        NetherNetDiscoveryServer::new(config, ice_socket, online_players, world_mgr).await?;

    tokio::try_join!(raknet_server.run(), nethernet_server.run())?;
    Ok(())
}
