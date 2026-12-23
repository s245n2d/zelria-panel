pub mod config;
pub mod game;
pub mod nethernet;
pub mod control;
pub mod plugin;
pub mod protocol;
pub mod raknet;

use std::sync::{Arc, atomic::AtomicU32};
use tracing::info;
use tracing_subscriber::EnvFilter;

use crate::config::ServerConfig;
use crate::game::{WorldManager, spawn_game_loop};
use crate::nethernet::NetherNetDiscoveryServer;
use crate::plugin::PluginManager;
use crate::raknet::RakNetServer;

#[tokio::main]
async fn main() -> std::io::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    info!("==========================================");
    info!("   ZelriaEngine v0.4.0 - Vanilla Bedrock  ");
    info!("   Paper-compatible & Ultra Low Resource  ");
    info!("==========================================");

    let config = ServerConfig::load_or_create("zelria.toml");

    // Scan, auto-convert Bukkit/Paper .jar plugins to native .zel and load
    if config.features.enable_paper_plugins {
        let mut plugin_mgr = PluginManager::new("plugins");
        let count = plugin_mgr.scan_convert_and_load();
        info!("[Zelria Core] Initialized {} active .zel plugins", count);
    } else {
        info!("[Zelria Core] Paper plugin system is disabled in config");
    }

    let sleep_mode = std::env::var("ZELRIA_SLEEP_MSG").is_ok();
    let world_mgr = Arc::new(WorldManager::new(config.clone()));
    if !sleep_mode {
        control::spawn_control_socket(world_mgr.clone());
        if config.features.enable_mob_ai {
            spawn_game_loop(world_mgr.clone());
        } else {
            info!("[Zelria Core] Mob AI game loop is disabled in config");
        }
    }

    let online_players = Arc::new(AtomicU32::new(0));

    let (raknet_server, ice_socket) =
        RakNetServer::bind(config.clone(), online_players.clone(), world_mgr.clone()).await?;
    let nethernet_server =
        NetherNetDiscoveryServer::new(config, ice_socket, online_players, world_mgr).await?;

    tokio::try_join!(raknet_server.run(), nethernet_server.run())?;
    Ok(())
}
