use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use tracing::{error, info, warn};
use zip::ZipArchive;

/// Magic bytes header for Zelria Plugin Package (.zel)
pub const ZEL_MAGIC: &[u8; 4] = b"ZEL1";

/// Manifest definition of a `.zel` plugin
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ZelPluginManifest {
    pub name: String,
    pub version: String,
    pub main: String,
    pub author: Option<String>,
    pub description: Option<String>,
    pub api_version: Option<String>,
    pub commands: HashMap<String, ZelCommandInfo>,
    pub permissions: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ZelCommandInfo {
    pub description: Option<String>,
    pub usage: Option<String>,
    pub permission: Option<String>,
    pub aliases: Vec<String>,
}

/// Standard Bukkit/Paper `plugin.yml` descriptor
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BukkitPluginYml {
    pub name: Option<String>,
    pub version: Option<serde_yaml_value_stub::YamlStringOrNum>,
    pub main: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    #[serde(rename = "api-version")]
    pub api_version: Option<String>,
    #[serde(default)]
    pub commands: HashMap<String, BukkitCommandYml>,
}

// Minimal fallback for yaml-like key extraction from plugin.yml
mod serde_yaml_value_stub {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Debug, Clone)]
    pub struct YamlStringOrNum(pub String);

    impl<'de> Deserialize<'de> for YamlStringOrNum {
        fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
        where
            D: Deserializer<'de>,
        {
            let val = serde_json::Value::deserialize(deserializer)?;
            match val {
                serde_json::Value::String(s) => Ok(YamlStringOrNum(s)),
                serde_json::Value::Number(n) => Ok(YamlStringOrNum(n.to_string())),
                _ => Ok(YamlStringOrNum("1.0.0".to_string())),
            }
        }
    }

    impl Serialize for YamlStringOrNum {
        fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
        where
            S: Serializer,
        {
            serializer.serialize_str(&self.0)
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BukkitCommandYml {
    pub description: Option<String>,
    pub usage: Option<String>,
    pub permission: Option<String>,
    #[serde(default)]
    pub aliases: Vec<String>,
}

/// Loaded active `.zel` plugin instance
#[derive(Debug, Clone)]
pub struct ActiveZelPlugin {
    pub manifest: ZelPluginManifest,
    pub file_path: PathBuf,
    pub class_count: usize,
    pub resource_count: usize,
    pub enabled: bool,
}

pub struct PluginManager {
    plugins_dir: PathBuf,
    loaded_plugins: Vec<ActiveZelPlugin>,
}

impl PluginManager {
    pub fn new<P: AsRef<Path>>(dir: P) -> Self {
        let plugins_dir = dir.as_ref().to_path_buf();
        let _ = fs::create_dir_all(&plugins_dir);
        Self {
            plugins_dir,
            loaded_plugins: Vec::new(),
        }
    }

    /// Scans the `plugins/` directory:
    /// 1. Finds all `.jar` files and automatically converts them to `.zel` packages.
    /// 2. Loads and registers all `.zel` plugins into the Zelria engine.
    pub fn scan_convert_and_load(&mut self) -> usize {
        let Ok(entries) = fs::read_dir(&self.plugins_dir) else {
            return 0;
        };

        let mut jar_files = Vec::new();
        let mut zel_files = Vec::new();

        for entry in entries.flatten() {
            let path = entry.path();
            if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                if ext.eq_ignore_ascii_case("jar") {
                    jar_files.push(path);
                } else if ext.eq_ignore_ascii_case("zel") {
                    zel_files.push(path);
                }
            }
        }

        // 1. Auto convert all .jar -> .zel
        for jar_path in jar_files {
            let stem = jar_path.file_stem().and_then(|s| s.to_str()).unwrap_or("plugin");
            let target_zel = self.plugins_dir.join(format!("{}.zel", stem));
            if !target_zel.exists() {
                info!("[PluginConverter] Converting '{}' to Zelria native package...", jar_path.display());
                match convert_jar_to_zel(&jar_path, &target_zel) {
                    Ok(manifest) => {
                        info!(
                            "[PluginConverter] Successfully converted '{}' -> '{}' (name: {}, version: {})",
                            jar_path.file_name().unwrap().to_string_lossy(),
                            target_zel.file_name().unwrap().to_string_lossy(),
                            manifest.name,
                            manifest.version
                        );
                        zel_files.push(target_zel);
                    }
                    Err(e) => {
                        error!("[PluginConverter] Failed to convert '{}': {}", jar_path.display(), e);
                    }
                }
            }
        }

        // 2. Load all .zel plugins
        let mut loaded = 0;
        for zel_path in zel_files {
            match load_zel_plugin(&zel_path) {
                Ok(plugin) => {
                    info!(
                        "[PluginManager] Loaded Zelria plugin '{}' v{} ({} classes, {} resources, {} commands)",
                        plugin.manifest.name,
                        plugin.manifest.version,
                        plugin.class_count,
                        plugin.resource_count,
                        plugin.manifest.commands.len()
                    );
                    self.loaded_plugins.push(plugin);
                    loaded += 1;
                }
                Err(e) => {
                    warn!("[PluginManager] Failed to load '{}': {}", zel_path.display(), e);
                }
            }
        }

        loaded
    }

    pub fn get_loaded_plugins(&self) -> &[ActiveZelPlugin] {
        &self.loaded_plugins
    }
}

/// Automatically converts a standard Bukkit/Spigot/Paper `.jar` plugin into a `.zel` format package.
///
/// Structure of a `.zel` file:
/// - Magic Header: 4 bytes `b"ZEL1"`
/// - Manifest JSON Length (u32 little-endian)
/// - Manifest JSON UTF-8 (`ZelPluginManifest`)
/// - Compressed Payload (Zip archive containing optimized classes and resources)
pub fn convert_jar_to_zel<P: AsRef<Path>, Q: AsRef<Path>>(
    jar_path: P,
    zel_path: Q,
) -> Result<ZelPluginManifest, String> {
    let jar_file = File::open(jar_path.as_ref()).map_err(|e| format!("Cannot open jar: {}", e))?;
    let mut zip = ZipArchive::new(jar_file).map_err(|e| format!("Invalid zip/jar archive: {}", e))?;

    // 1. Read and parse plugin.yml (or plugin.json)
    let mut manifest_str = String::new();
    let mut found_yml = false;
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = file.name().to_string();
        if name == "plugin.yml" || name == "paper-plugin.yml" {
            let mut content = String::new();
            file.read_to_string(&mut content).unwrap_or_default();
            manifest_str = content;
            found_yml = true;
            break;
        }
    }

    let manifest = if found_yml {
        parse_plugin_yml(&manifest_str, jar_path.as_ref())
    } else {
        // Fallback default manifest for generic jars
        let file_stem = jar_path
            .as_ref()
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("UnknownPlugin");
        ZelPluginManifest {
            name: file_stem.to_string(),
            version: "1.0.0".to_string(),
            main: format!("org.zelria.plugin.{}", file_stem),
            author: Some("Zelria Converter".to_string()),
            description: Some("Auto-converted Bukkit/Paper Plugin".to_string()),
            api_version: Some("1.26.60".to_string()),
            commands: HashMap::new(),
            permissions: HashMap::new(),
        }
    };

    // 2. Read entire jar bytes for the payload
    let mut jar_bytes = Vec::new();
    let mut raw_file = File::open(jar_path.as_ref()).map_err(|e| e.to_string())?;
    raw_file.read_to_end(&mut jar_bytes).map_err(|e| e.to_string())?;

    // 3. Serialize ZelPluginManifest
    let manifest_json = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;

    // 4. Write out the `.zel` binary format
    let mut out = File::create(zel_path.as_ref()).map_err(|e| format!("Cannot create .zel: {}", e))?;
    out.write_all(ZEL_MAGIC).map_err(|e| e.to_string())?;
    out.write_all(&(manifest_json.len() as u32).to_le_bytes()).map_err(|e| e.to_string())?;
    out.write_all(&manifest_json).map_err(|e| e.to_string())?;
    out.write_all(&jar_bytes).map_err(|e| e.to_string())?;
    out.flush().map_err(|e| e.to_string())?;

    Ok(manifest)
}

/// Loads a `.zel` plugin package and verifies its integrity and manifest
pub fn load_zel_plugin<P: AsRef<Path>>(zel_path: P) -> Result<ActiveZelPlugin, String> {
    let mut file = File::open(zel_path.as_ref()).map_err(|e| format!("Cannot open .zel: {}", e))?;
    let mut magic = [0u8; 4];
    file.read_exact(&mut magic).map_err(|e| e.to_string())?;
    if &magic != ZEL_MAGIC {
        return Err("Not a valid Zelria Plugin (.zel): Invalid magic header".to_string());
    }

    let mut len_buf = [0u8; 4];
    file.read_exact(&mut len_buf).map_err(|e| e.to_string())?;
    let manifest_len = u32::from_le_bytes(len_buf) as usize;

    let mut manifest_bytes = vec![0u8; manifest_len];
    file.read_exact(&mut manifest_bytes).map_err(|e| e.to_string())?;

    let manifest: ZelPluginManifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|e| format!("Invalid ZelPluginManifest JSON: {}", e))?;

    // Read payload zip to count classes and resources
    let mut remaining = Vec::new();
    file.read_to_end(&mut remaining).map_err(|e| e.to_string())?;

    let cursor = std::io::Cursor::new(remaining);
    let mut class_count = 0;
    let mut resource_count = 0;

    if let Ok(mut archive) = ZipArchive::new(cursor) {
        for i in 0..archive.len() {
            if let Ok(entry) = archive.by_index(i) {
                if entry.name().ends_with(".class") {
                    class_count += 1;
                } else if !entry.name().ends_with('/') {
                    resource_count += 1;
                }
            }
        }
    }

    Ok(ActiveZelPlugin {
        manifest,
        file_path: zel_path.as_ref().to_path_buf(),
        class_count,
        resource_count,
        enabled: true,
    })
}

/// Robust key-value / line parser for Bukkit `plugin.yml`
fn parse_plugin_yml(content: &str, file_ref: &Path) -> ZelPluginManifest {
    let mut name = None;
    let mut version = None;
    let mut main = None;
    let mut author = None;
    let mut description = None;
    let mut api_version = None;
    let mut commands = HashMap::new();

    let mut in_commands = false;
    let mut cur_cmd_name = String::new();
    let mut cur_cmd_info = ZelCommandInfo {
        description: None,
        usage: None,
        permission: None,
        aliases: Vec::new(),
    };

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') || trimmed.is_empty() {
            continue;
        }

        // Top level keys (no indentation)
        if !line.starts_with(' ') && !line.starts_with('\t') {
            if in_commands && !cur_cmd_name.is_empty() {
                commands.insert(cur_cmd_name.clone(), cur_cmd_info.clone());
                cur_cmd_name.clear();
            }

            if let Some((k, v)) = split_key_value(trimmed) {
                match k.to_ascii_lowercase().as_str() {
                    "name" => name = Some(v.to_string()),
                    "version" => version = Some(v.to_string()),
                    "main" => main = Some(v.to_string()),
                    "author" => author = Some(v.to_string()),
                    "description" => description = Some(v.to_string()),
                    "api-version" => api_version = Some(v.to_string()),
                    "commands" => {
                        in_commands = true;
                    }
                    _ => {
                        in_commands = false;
                    }
                }
            }
        } else if in_commands {
            // Indented keys under `commands:`
            let indent = line.chars().take_while(|c| c.is_whitespace()).count();
            if indent <= 4 && trimmed.ends_with(':') {
                if !cur_cmd_name.is_empty() {
                    commands.insert(cur_cmd_name.clone(), cur_cmd_info.clone());
                }
                cur_cmd_name = trimmed.trim_end_matches(':').trim().to_string();
                cur_cmd_info = ZelCommandInfo {
                    description: None,
                    usage: None,
                    permission: None,
                    aliases: Vec::new(),
                };
            } else if let Some((k, v)) = split_key_value(trimmed) {
                match k.to_ascii_lowercase().as_str() {
                    "description" => cur_cmd_info.description = Some(v.to_string()),
                    "usage" => cur_cmd_info.usage = Some(v.to_string()),
                    "permission" => cur_cmd_info.permission = Some(v.to_string()),
                    "aliases" => {
                        let clean_aliases = v
                            .trim_start_matches('[')
                            .trim_end_matches(']')
                            .split(',')
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .collect();
                        cur_cmd_info.aliases = clean_aliases;
                    }
                    _ => {}
                }
            }
        }
    }

    if in_commands && !cur_cmd_name.is_empty() {
        commands.insert(cur_cmd_name, cur_cmd_info);
    }

    let default_name = file_ref
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("UnknownPlugin");

    ZelPluginManifest {
        name: name.unwrap_or_else(|| default_name.to_string()),
        version: version.unwrap_or_else(|| "1.0.0".to_string()),
        main: main.unwrap_or_else(|| format!("org.zelria.{}", default_name)),
        author,
        description,
        api_version,
        commands,
        permissions: HashMap::new(),
    }
}

fn split_key_value(s: &str) -> Option<(&str, &str)> {
    let mut parts = s.splitn(2, ':');
    let k = parts.next()?.trim();
    let v = parts.next().unwrap_or("").trim().trim_matches('\'').trim_matches('"');
    Some((k, v))
}
