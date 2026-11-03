use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomRecipeConfig {
    pub recipe_id: String,
    pub input_item_id: i16,
    pub input_count: u16,
    pub output_item_id: i16,
    pub output_count: u16,
    pub crafting_block: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeatureConfig {
    #[serde(default = "default_true")]
    pub enable_custom_recipes: bool,
    #[serde(default = "default_true")]
    pub enable_advancements: bool,
    #[serde(default = "default_true")]
    pub enable_mob_ai: bool,
    #[serde(default = "default_true")]
    pub enable_block_physics: bool,
    #[serde(default = "default_true")]
    pub enable_paper_plugins: bool,
    #[serde(default = "default_true")]
    pub enable_natural_mob_spawning: bool,
    #[serde(default = "default_true")]
    pub enable_world_persistence: bool,
    #[serde(default = "default_true")]
    pub enable_dimensions: bool,
}

fn default_true() -> bool {
    true
}

impl Default for FeatureConfig {
    fn default() -> Self {
        Self {
            enable_custom_recipes: true,
            enable_advancements: true,
            enable_mob_ai: true,
            enable_block_physics: true,
            enable_paper_plugins: true,
            enable_natural_mob_spawning: true,
            enable_world_persistence: true,
            enable_dimensions: true,
        }
    }
}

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
    #[serde(default)]
    pub features: FeatureConfig,
    #[serde(default)]
    pub custom_recipes: Vec<CustomRecipeConfig>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind_address: "0.0.0.0".to_string(),
            port: 19132,
            server_name: "Zelria".to_string(),
            motd_line1: "§b§lZelria Server§r §8| §aVanilla Bedrock".to_string(),
            motd_line2: "§7High Performance Paper-like Engine".to_string(),
            // Matches Minecraft Bedrock 1.26.60
            protocol_version: 2225,
            minecraft_version: "1.26.60".to_string(),
            max_players: 1000,
            default_gamemode: "Survival".to_string(),
            features: FeatureConfig::default(),
            custom_recipes: vec![
                CustomRecipeConfig {
                    recipe_id: "zelria:recipe_emerald_sword".to_string(),
                    input_item_id: 388, // Emerald
                    input_count: 2,
                    output_item_id: 276, // Diamond Sword
                    output_count: 1,
                    crafting_block: "crafting_table".to_string(),
                },
                CustomRecipeConfig {
                    recipe_id: "zelria:recipe_dirt_to_diamond".to_string(),
                    input_item_id: 3, // Dirt
                    input_count: 9,
                    output_item_id: 264, // Diamond
                    output_count: 1,
                    crafting_block: "crafting_table".to_string(),
                },
            ],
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
