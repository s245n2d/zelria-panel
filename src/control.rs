//! Localhost-only control socket used by the separate management panel process.
//! Protocol: one request line per connection, one response body back.
//!   `players`        -> JSON player list
//!   `cmd <command>`  -> runs a console command, returns a text result

use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tracing::{info, warn};

use crate::game::WorldManager;

pub const CONTROL_ADDR: &str = "127.0.0.1:25580";

pub fn spawn_control_socket(world_mgr: Arc<WorldManager>) {
    tokio::spawn(async move {
        let listener = match TcpListener::bind(CONTROL_ADDR).await {
            Ok(l) => l,
            Err(e) => {
                warn!("[Control] Failed to bind {}: {}", CONTROL_ADDR, e);
                return;
            }
        };
        info!("[Control] Panel control socket on {}", CONTROL_ADDR);
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                continue;
            };
            let wm = world_mgr.clone();
            tokio::spawn(async move {
                let (rd, mut wr) = stream.into_split();
                let mut reader = BufReader::new(rd);
                let mut line = String::new();
                if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                    return;
                }
                let line = line.trim_end();
                let resp = if line == "players" {
                    wm.console_players_json().await
                } else if let Some(c) = line.strip_prefix("cmd ") {
                    wm.console_command(c).await
                } else {
                    "unknown request".to_string()
                };
                let _ = wr.write_all(resp.as_bytes()).await;
                let _ = wr.shutdown().await;
            });
        }
    });
}
