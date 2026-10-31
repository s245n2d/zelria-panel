use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    pub bind_address: String,
    pub port: u16,
    pub server_name: String,
    pub motd_line1: String,
    pub motd_line2: String,
    pub protocol_version: u32,
    pub minecraft_version: String,
    pub max_players: u32,
    pub default_gamemode: String,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind_address: "0.0.0.0".to_string(),
            port: 19132,
            server_name: "Zelria".to_string(),
            motd_line1: "§b§lZELRIA§r §8| §eMinigames & Party".to_string(),
            motd_line2: "§aPowered by ZelriaEngine".to_string(),
            // Bedrock 1.21.x protocol version (RakNet ping displays server regardless of version)
            protocol_version: 776,
            minecraft_version: "1.21.60".to_string(),
            max_players: 1000,
            default_gamemode: "Adventure".to_string(),
        }
    }
}

impl ServerConfig {
    pub fn load_or_create<P: AsRef<Path>>(path: P) -> Self {
        let path_ref = path.as_ref();
        if path_ref.exists() {
            if let Ok(contents) = fs::read_to_string(path_ref) {
                if let Ok(cfg) = toml::from_str::<ServerConfig>(&contents) {
                    return cfg;
                }
            }
        }
        let default_cfg = Self::default();
        if let Ok(serialized) = toml::to_string_pretty(&default_cfg) {
            let _ = fs::write(path_ref, serialized);
        }
        default_cfg
    }
}
