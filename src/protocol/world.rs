use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::{OnceLock, RwLock};

use crate::protocol::{write_var_int, write_var_uint};

// Exact Bedrock 1.26.60 Block Network IDs (FNV-1a 32-bit state hashes)
pub const BLOCK_AIR: u32 = 3_690_217_760;              // minecraft:air
pub const BLOCK_STONE: u32 = 2_150_698_529;            // minecraft:stone
pub const BLOCK_GRASS: u32 = 3_727_763_636;            // minecraft:grass_block
pub const BLOCK_DIRT: u32 = 2186211206;             // minecraft:dirt
pub const BLOCK_BEDROCK: u32 = 4_121_722_107;          // minecraft:bedrock
pub const BLOCK_COBBLESTONE: u32 = 1741778478;      // minecraft:cobblestone
pub const BLOCK_OAK_WOOD: u32 = 825916963;         // minecraft:oak_wood
pub const BLOCK_OAK_LEAVES: u32 = 2110714365;       // minecraft:oak_leaves
pub const BLOCK_OAK_PLANKS: u32 = 1921718966;       // minecraft:oak_planks
pub const BLOCK_GLASS: u32 = 927_668_178;              // minecraft:glass
pub const BLOCK_WHITE_WOOL: u32 = 2425811598;       // minecraft:wool
pub const BLOCK_TORCH: u32 = 4090812401;            // minecraft:torch
pub const BLOCK_WATER: u32 = 1211861802;            // minecraft:water
pub const BLOCK_SAND: u32 = 138639715;             // minecraft:sand
pub const BLOCK_GRAVEL: u32 = 1529044762;           // minecraft:gravel
pub const BLOCK_IRON_BLOCK: u32 = 3_355_896_927;       // minecraft:iron_block
pub const BLOCK_GOLD_BLOCK: u32 = 1_549_804_739;       // minecraft:gold_block
pub const BLOCK_DIAMOND_BLOCK: u32 = 1_460_042_000;    // minecraft:diamond_block
pub const BLOCK_EMERALD_BLOCK: u32 = 770_369_380;      // minecraft:emerald_block
pub const BLOCK_SEA_LANTERN: u32 = 3_369_464_788;      // minecraft:sea_lantern
pub const BLOCK_GLOWSTONE: u32 = 2_254_044_004;        // minecraft:glowstone
pub const BLOCK_REDSTONE_WIRE: u32 = 3994633841;    // minecraft:redstone_wire
pub const BLOCK_REDSTONE_TORCH: u32 = 996014513;   // minecraft:redstone_torch
pub const BLOCK_LEVER: u32 = 3100008208;            // minecraft:lever
pub const BLOCK_STONE_BUTTON: u32 = 761806540;     // minecraft:stone_button
pub const BLOCK_REPEATER: u32 = 2801121431;         // minecraft:unpowered_repeater
pub const BLOCK_COMPARATOR: u32 = 2686168944;       // minecraft:unpowered_comparator
pub const BLOCK_PISTON: u32 = 1899755433;           // minecraft:piston
pub const BLOCK_CRAFTING_TABLE: u32 = 1752181952;   // minecraft:crafting_table
pub const BLOCK_FURNACE: u32 = 1875646683;          // minecraft:furnace
pub const BLOCK_NETHERRACK: u32 = 2150861248;       // minecraft:netherrack
pub const BLOCK_LAVA: u32 = 2765474998;             // minecraft:lava
pub const BLOCK_END_STONE: u32 = 3041101143;        // minecraft:end_stone
pub const BLOCK_OBSIDIAN: u32 = 2781850042;         // minecraft:obsidian
pub const BLOCK_PORTAL: u32 = 1_492_810_394;           // minecraft:portal
pub const BLOCK_END_PORTAL: u32 = 2_194_810_293;       // minecraft:end_portal
pub const BLOCK_ENCHANTING_TABLE: u32 = 1230080101;  // minecraft:enchanting_table
pub const BLOCK_BREWING_STAND: u32 = 1742101107;     // minecraft:brewing_stand
pub const BLOCK_ANVIL: u32 = 2342441603;             // minecraft:anvil
pub const BLOCK_HOPPER: u32 = 3036911681;            // minecraft:hopper
pub const BLOCK_CHEST: u32 = 3162850062;             // minecraft:chest

pub const BLOCK_DEEPSLATE: u32 = 994207970;
pub const BLOCK_COAL_ORE: u32 = 685383673;
pub const BLOCK_DEEPSLATE_COAL_ORE: u32 = 680219455;
pub const BLOCK_IRON_ORE: u32 = 2032622302;
pub const BLOCK_DEEPSLATE_IRON_ORE: u32 = 1047475280;
pub const BLOCK_COPPER_ORE: u32 = 2816483885;
pub const BLOCK_DEEPSLATE_COPPER_ORE: u32 = 2179689791;
pub const BLOCK_GOLD_ORE: u32 = 2144082742;
pub const BLOCK_DEEPSLATE_GOLD_ORE: u32 = 360452980;
pub const BLOCK_REDSTONE_ORE: u32 = 180213920;
pub const BLOCK_DEEPSLATE_REDSTONE_ORE: u32 = 299238750;
pub const BLOCK_LAPIS_ORE: u32 = 2930261704;
pub const BLOCK_DEEPSLATE_LAPIS_ORE: u32 = 3369869386;
pub const BLOCK_DIAMOND_ORE: u32 = 1419890941;
pub const BLOCK_DEEPSLATE_DIAMOND_ORE: u32 = 811072115;
pub const BLOCK_SHORT_GRASS: u32 = 2827903781;
pub const BLOCK_POPPY: u32 = 3417975282;
pub const BLOCK_DANDELION: u32 = 2383143704;
pub const BLOCK_SANDSTONE: u32 = 2754680827;
pub const BLOCK_CACTUS: u32 = 269582903;
pub const BLOCK_SNOW: u32 = 2267532340;
pub const BLOCK_ICE: u32 = 107547877;
pub const BLOCK_BIRCH_LOG: u32 = 1423805714;
pub const BLOCK_BIRCH_LEAVES: u32 = 1740500456;
pub const BLOCK_SPRUCE_LOG: u32 = 507450469;
pub const BLOCK_SPRUCE_LEAVES: u32 = 1404704691;
pub const BLOCK_CLAY: u32 = 666874214;

const SUBCHUNK_VERSION: u8 = 9;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomBlockPlacement {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub block: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CustomMapData {
    pub name: String,
    pub author: String,
    pub blocks: Vec<CustomBlockPlacement>,
}

pub fn block_name_to_id(name: &str) -> Option<u32> {
    match name.trim().to_ascii_lowercase().as_str() {
        "air" | "minecraft:air" => Some(BLOCK_AIR),
        "stone" | "minecraft:stone" => Some(BLOCK_STONE),
        "grass" | "grass_block" | "minecraft:grass_block" => Some(BLOCK_GRASS),
        "dirt" | "minecraft:dirt" => Some(BLOCK_DIRT),
        "bedrock" | "minecraft:bedrock" => Some(BLOCK_BEDROCK),
        "cobblestone" | "cobble" | "minecraft:cobblestone" => Some(BLOCK_COBBLESTONE),
        "wood" | "log" | "oak_log" | "oak_wood" => Some(BLOCK_OAK_WOOD),
        "planks" | "oak_planks" => Some(BLOCK_OAK_PLANKS),
        "leaves" | "oak_leaves" => Some(BLOCK_OAK_LEAVES),
        "glass" | "minecraft:glass" => Some(BLOCK_GLASS),
        "wool" | "white_wool" => Some(BLOCK_WHITE_WOOL),
        "torch" | "minecraft:torch" => Some(BLOCK_TORCH),
        "water" | "minecraft:water" => Some(BLOCK_WATER),
        "sand" | "minecraft:sand" => Some(BLOCK_SAND),
        "gravel" | "minecraft:gravel" => Some(BLOCK_GRAVEL),
        "iron" | "iron_block" => Some(BLOCK_IRON_BLOCK),
        "gold" | "gold_block" => Some(BLOCK_GOLD_BLOCK),
        "diamond" | "diamond_block" => Some(BLOCK_DIAMOND_BLOCK),
        "emerald" | "emerald_block" => Some(BLOCK_EMERALD_BLOCK),
        "sea_lantern" | "lantern" => Some(BLOCK_SEA_LANTERN),
        "glowstone" => Some(BLOCK_GLOWSTONE),
        "obsidian" | "minecraft:obsidian" => Some(BLOCK_OBSIDIAN),
        "portal" | "nether_portal" => Some(BLOCK_PORTAL),
        "end_portal" => Some(BLOCK_END_PORTAL),
        "enchanting_table" | "enchantment_table" => Some(BLOCK_ENCHANTING_TABLE),
        "brewing_stand" => Some(BLOCK_BREWING_STAND),
        "anvil" => Some(BLOCK_ANVIL),
        "hopper" => Some(BLOCK_HOPPER),
        "chest" => Some(BLOCK_CHEST),
        "piston" => Some(BLOCK_PISTON),
        _ => None,
    }
}

pub fn block_id_to_name(id: u32) -> &'static str {
    match id {
        BLOCK_AIR => "air",
        BLOCK_STONE => "stone",
        BLOCK_GRASS => "grass_block",
        BLOCK_DIRT => "dirt",
        BLOCK_BEDROCK => "bedrock",
        BLOCK_COBBLESTONE => "cobblestone",
        BLOCK_OAK_WOOD => "oak_wood",
        BLOCK_OAK_PLANKS => "oak_planks",
        BLOCK_OAK_LEAVES => "oak_leaves",
        BLOCK_GLASS => "glass",
        BLOCK_WHITE_WOOL => "white_wool",
        BLOCK_TORCH => "torch",
        BLOCK_WATER => "water",
        BLOCK_SAND => "sand",
        BLOCK_GRAVEL => "gravel",
        BLOCK_IRON_BLOCK => "iron_block",
        BLOCK_GOLD_BLOCK => "gold_block",
        BLOCK_DIAMOND_BLOCK => "diamond_block",
        BLOCK_EMERALD_BLOCK => "emerald_block",
        BLOCK_SEA_LANTERN => "sea_lantern",
        BLOCK_GLOWSTONE => "glowstone",
        _ => "stone",
    }
}

/// Maps a broken block network ID to its vanilla drop (item_id, count) using exact Bedrock 1.26.x NetworkIDs.
pub fn block_to_drop_item(block_id: u32) -> Option<(i16, u16)> {
    match block_id {
        BLOCK_STONE | BLOCK_COBBLESTONE | BLOCK_DEEPSLATE => Some((4, 1)), // Cobblestone
        BLOCK_GRASS | BLOCK_DIRT => Some((3, 1)),                          // Dirt
        BLOCK_OAK_WOOD | BLOCK_BIRCH_LOG | BLOCK_SPRUCE_LOG => Some((17, 1)), // Log
        BLOCK_OAK_PLANKS => Some((5, 1)),                                  // Oak Planks
        BLOCK_SAND | BLOCK_SANDSTONE => Some((12, 1)),                     // Sand
        BLOCK_GRAVEL => Some((13, 1)),                                     // Gravel
        BLOCK_COAL_ORE | BLOCK_DEEPSLATE_COAL_ORE => Some((304, 1)),       // Coal
        BLOCK_IRON_ORE | BLOCK_DEEPSLATE_IRON_ORE => Some((516, 1)),       // Raw Iron
        BLOCK_GOLD_ORE | BLOCK_DEEPSLATE_GOLD_ORE => Some((517, 1)),       // Raw Gold
        BLOCK_DIAMOND_ORE | BLOCK_DEEPSLATE_DIAMOND_ORE => Some((306, 1)), // Diamond
        BLOCK_REDSTONE_ORE | BLOCK_DEEPSLATE_REDSTONE_ORE => Some((376, 4)), // Redstone
        BLOCK_LAPIS_ORE | BLOCK_DEEPSLATE_LAPIS_ORE => Some((417, 4)),     // Lapis Lazuli
        BLOCK_CRAFTING_TABLE => Some((58, 1)),
        BLOCK_FURNACE => Some((61, 1)),
        BLOCK_TORCH => Some((50, 1)),
        BLOCK_CHEST => Some((54, 1)),
        BLOCK_WHITE_WOOL => Some((35, 1)),
        BLOCK_OBSIDIAN => Some((49, 1)),
        BLOCK_GLOWSTONE => Some((89, 1)),
        _ => None,
    }
}

/// Maps a held item ID to the block network ID to place in the world.
pub fn item_to_place_block(item_id: i16) -> Option<u32> {
    match item_id {
        1 => Some(BLOCK_STONE),
        2 => Some(BLOCK_GRASS),
        3 => Some(BLOCK_DIRT),
        4 => Some(BLOCK_COBBLESTONE),
        5 => Some(BLOCK_OAK_PLANKS),
        12 => Some(BLOCK_SAND),
        13 => Some(BLOCK_GRAVEL),
        17 => Some(BLOCK_OAK_WOOD),
        20 => Some(BLOCK_GLASS),
        35 => Some(BLOCK_WHITE_WOOL),
        49 => Some(BLOCK_OBSIDIAN),
        50 => Some(BLOCK_TORCH),
        54 => Some(BLOCK_CHEST),
        58 => Some(BLOCK_CRAFTING_TABLE),
        61 => Some(BLOCK_FURNACE),
        89 => Some(BLOCK_GLOWSTONE),
        _ => None,
    }
}

pub fn load_custom_map(path: &str) -> CustomMapData {
    let p = Path::new(path);
    if let Ok(content) = fs::read_to_string(p)
        && let Ok(data) = serde_json::from_str::<CustomMapData>(&content)
    {
        return data;
    }

    // Create default sample custom_hub.json with a Zelria Floating Star above Spawn
    let default_map = CustomMapData {
        name: "Zelria Grand Hub Custom Decorations".to_string(),
        author: "Zelria Builder".to_string(),
        blocks: vec![
            CustomBlockPlacement { x: 0, y: 78, z: 0, block: "diamond_block".to_string() },
            CustomBlockPlacement { x: 1, y: 78, z: 0, block: "sea_lantern".to_string() },
            CustomBlockPlacement { x: -1, y: 78, z: 0, block: "sea_lantern".to_string() },
            CustomBlockPlacement { x: 0, y: 78, z: 1, block: "sea_lantern".to_string() },
            CustomBlockPlacement { x: 0, y: 78, z: -1, block: "sea_lantern".to_string() },
            CustomBlockPlacement { x: 0, y: 79, z: 0, block: "gold_block".to_string() },
        ],
    };
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json_str) = serde_json::to_string_pretty(&default_map) {
        let _ = fs::write(p, json_str);
    }
    default_map
}

pub fn load_saved_world_blocks(path: &str) -> HashMap<(i32, i32, i32), u32> {
    use flate2::read::GzDecoder;
    use std::io::Read;

    let mut map = HashMap::new();
    let p = Path::new(path);
    if !p.exists() {
        return map;
    }
    if let Ok(raw) = fs::read(p) {
        // Try gzipped binary format ("ZELW") first
        let mut dec = GzDecoder::new(&raw[..]);
        let mut bin = Vec::new();
        if dec.read_to_end(&mut bin).is_ok() && bin.len() >= 8 && &bin[0..4] == b"ZELW" {
            let count = u32::from_le_bytes(bin[4..8].try_into().unwrap_or([0; 4])) as usize;
            let mut off = 8;
            for _ in 0..count {
                if off + 16 > bin.len() {
                    break;
                }
                let x = i32::from_le_bytes(bin[off..off + 4].try_into().unwrap());
                let y = i32::from_le_bytes(bin[off + 4..off + 8].try_into().unwrap());
                let z = i32::from_le_bytes(bin[off + 8..off + 12].try_into().unwrap());
                let id = u32::from_le_bytes(bin[off + 12..off + 16].try_into().unwrap());
                map.insert((x, y, z), id);
                off += 16;
            }
            return map;
        }
        // Fallback: legacy JSON format
        if let Ok(content) = String::from_utf8(raw) {
            if let Ok(data) = serde_json::from_str::<CustomMapData>(&content) {
                for b in data.blocks {
                    if let Some(id) = block_name_to_id(&b.block) {
                        map.insert((b.x, b.y, b.z), id);
                    }
                }
            }
        }
    }
    map
}

pub fn save_custom_map(path: &str, blocks: &HashMap<(i32, i32, i32), u32>) -> usize {
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use std::io::Write;

    let count = blocks.len();
    if let Some(parent) = Path::new(path).parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut raw = Vec::with_capacity(8 + count * 16);
    raw.extend_from_slice(b"ZELW");
    raw.extend_from_slice(&(count as u32).to_le_bytes());
    for (&(x, y, z), &id) in blocks {
        raw.extend_from_slice(&x.to_le_bytes());
        raw.extend_from_slice(&y.to_le_bytes());
        raw.extend_from_slice(&z.to_le_bytes());
        raw.extend_from_slice(&id.to_le_bytes());
    }
    if let Ok(file) = fs::File::create(path) {
        let mut enc = GzEncoder::new(file, Compression::best());
        let _ = enc.write_all(&raw);
        let _ = enc.finish();
    }
    count
}

/// Writes a single-value (0 bits per entry) block storage palette
fn write_single_block_storage(buf: &mut Vec<u8>, block_network_id: u32) {
    buf.push(1);
    write_var_int(buf, block_network_id as i32);
}

/// Writes a 16x16x16 subchunk block storage by automatically deduplicating the palette
fn write_subchunk_from_blocks(buf: &mut Vec<u8>, blocks: &[u32; 4096]) {
    let first = blocks[0];
    if blocks.iter().all(|&b| b == first) {
        write_single_block_storage(buf, first);
        return;
    }

    let mut palette = Vec::with_capacity(16);
    palette.push(BLOCK_AIR);
    let mut indices = [0u8; 4096];

    for (i, &b) in blocks.iter().enumerate() {
        let pos = if let Some(idx) = palette.iter().position(|&p| p == b) {
            idx as u8
        } else {
            let idx = palette.len() as u8;
            palette.push(b);
            idx
        };
        indices[i] = pos;
    }

    let bits_per_entry: u8 = match palette.len() {
        0..=2 => 1,
        3..=4 => 2,
        5..=8 => 3,
        9..=16 => 4,
        17..=32 => 5,
        33..=64 => 6,
        _ => 8,
    };

    buf.push((bits_per_entry << 1) | 1);
    let blocks_per_word = 32 / (bits_per_entry as usize);
    let word_count = 4096_usize.div_ceil(blocks_per_word);
    let mask = (1u32 << bits_per_entry) - 1;

    let mut block_idx = 0;
    for _ in 0..word_count {
        let mut word = 0u32;
        for slot in 0..blocks_per_word {
            if block_idx < 4096 {
                let palette_idx = u32::from(indices[block_idx]) & mask;
                word |= palette_idx << (slot * (bits_per_entry as usize));
                block_idx += 1;
            }
        }
        buf.extend_from_slice(&word.to_le_bytes());
    }

    write_var_int(buf, palette.len() as i32);
    for &block_id in &palette {
        write_var_int(buf, block_id as i32);
    }
}

#[inline]
fn subchunk_idx(lx: i32, ly: i32, lz: i32) -> usize {
    ((lx as usize) * 16 + (lz as usize)) * 16 + (ly as usize)
}

#[inline]
fn pseudo_noise(x: i32, z: i32) -> f32 {
    let mut n = (x.wrapping_mul(374761393) ^ z.wrapping_mul(668265263)) as u32;
    n = (n ^ (n >> 13)).wrapping_mul(1274126177);
    (n as f32) / (u32::MAX as f32)
}

#[inline]
fn set_if_in_chunk(
    blocks: &mut [u32; 4096],
    chunk_x: i32,
    chunk_z: i32,
    y_base: i32,
    wx: i32,
    wy: i32,
    wz: i32,
    block_id: u32,
) {
    let lx = wx - chunk_x * 16;
    let lz = wz - chunk_z * 16;
    let ly = wy - y_base;
    if (0..16).contains(&lx) && (0..16).contains(&ly) && (0..16).contains(&lz) {
        blocks[subchunk_idx(lx, ly, lz)] = block_id;
    }
}

#[inline]
fn hash3(x: i32, y: i32, z: i32, seed: u32) -> u32 {
    let mut n = (x as u32).wrapping_mul(374761393)
        ^ (y as u32).wrapping_mul(1274126177)
        ^ (z as u32).wrapping_mul(668265263)
        ^ seed.wrapping_mul(2246822519);
    n = (n ^ (n >> 15)).wrapping_mul(2246822519);
    n = (n ^ (n >> 13)).wrapping_mul(3266489917);
    n ^ (n >> 16)
}

#[inline]
fn lattice(x: i32, y: i32, z: i32, seed: u32) -> f32 {
    (hash3(x, y, z, seed) & 0xFFFF) as f32 / 65535.0
}

#[inline]
fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

fn value_noise_2d(x: f32, z: f32, seed: u32) -> f32 {
    let x0 = x.floor();
    let z0 = z.floor();
    let fx = smooth(x - x0);
    let fz = smooth(z - z0);
    let (ix, iz) = (x0 as i32, z0 as i32);
    let a = lattice(ix, 0, iz, seed);
    let b = lattice(ix + 1, 0, iz, seed);
    let c = lattice(ix, 0, iz + 1, seed);
    let d = lattice(ix + 1, 0, iz + 1, seed);
    let top = a + (b - a) * fx;
    let bot = c + (d - c) * fx;
    top + (bot - top) * fz
}

fn value_noise_3d(x: f32, y: f32, z: f32, seed: u32) -> f32 {
    let x0 = x.floor();
    let y0 = y.floor();
    let z0 = z.floor();
    let fx = smooth(x - x0);
    let fy = smooth(y - y0);
    let fz = smooth(z - z0);
    let (ix, iy, iz) = (x0 as i32, y0 as i32, z0 as i32);
    let mut v = [0.0f32; 8];
    for (i, item) in v.iter_mut().enumerate() {
        let dx = (i & 1) as i32;
        let dy = ((i >> 1) & 1) as i32;
        let dz = ((i >> 2) & 1) as i32;
        *item = lattice(ix + dx, iy + dy, iz + dz, seed);
    }
    let x00 = v[0] + (v[1] - v[0]) * fx;
    let x10 = v[2] + (v[3] - v[2]) * fx;
    let x01 = v[4] + (v[5] - v[4]) * fx;
    let x11 = v[6] + (v[7] - v[6]) * fx;
    let y0v = x00 + (x10 - x00) * fy;
    let y1v = x01 + (x11 - x01) * fy;
    y0v + (y1v - y0v) * fz
}

fn fbm_2d(x: f32, z: f32, octaves: u32, seed: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 1.0;
    let mut norm = 0.0;
    let mut freq = 1.0;
    for o in 0..octaves {
        sum += value_noise_2d(x * freq, z * freq, seed.wrapping_add(o * 101)) * amp;
        norm += amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    sum / norm
}

const SEA_LEVEL: i32 = 62;

/// Natural terrain height (Y of the top solid block) for a world column.
pub fn natural_surface_height(wx: i32, wz: i32) -> i32 {
    let fx = wx as f32;
    let fz = wz as f32;
    let continent = fbm_2d(fx / 300.0, fz / 300.0, 3, 11);
    let detail = fbm_2d(fx / 70.0, fz / 70.0, 4, 23);
    let peaks = fbm_2d(fx / 160.0, fz / 160.0, 3, 37);

    let mut h = 63.0 + (continent - 0.5) * 36.0 + (detail - 0.5) * 16.0;
    if continent > 0.58 {
        h += (continent - 0.58) * peaks * 140.0;
    }
    h as i32
}

/// Returns the natural terrain block at world coordinates `(wx, wy, wz)`.
pub fn natural_block_at(wx: i32, wy: i32, wz: i32) -> u32 {
    if wy < -64 || wy >= 320 {
        return BLOCK_AIR;
    }
    let h = natural_surface_height(wx, wz);
    if wy > h {
        if wy <= SEA_LEVEL {
            return BLOCK_WATER;
        }
        if is_tree_origin(wx, wz, h) {
            let trunk = 4 + (hash3(wx, 3, wz, 556) % 3) as i32;
            if wy <= h + trunk {
                return BLOCK_OAK_WOOD;
            }
        }
        return BLOCK_AIR;
    }
    if wy == -64 || (wy < -59 && (hash3(wx, wy, wz, 5) % 5) as i32 > (wy + 64)) {
        return BLOCK_BEDROCK;
    }
    let beach = h <= SEA_LEVEL + 1;
    if wy == h {
        return if beach {
            if h < SEA_LEVEL && hash3(wx, 0, wz, 17) % 4 == 0 {
                BLOCK_GRAVEL
            } else {
                BLOCK_SAND
            }
        } else {
            BLOCK_GRASS
        };
    }
    if wy >= h - 3 {
        return if beach { BLOCK_SAND } else { BLOCK_DIRT };
    }
    let deep = wy < 0 || (wy < 8 && hash3(wx, wy, wz, 9) % 8 < (8 - wy) as u32);
    if wy > -60 && wy < h - 6 && cave_at(wx, wy, wz) == Cave::Carved {
        return if wy < -54 { BLOCK_LAVA } else { BLOCK_AIR };
    }
    if let Some(ore) = ore_at(wx, wy, wz, deep) {
        return ore;
    }
    if deep { BLOCK_DEEPSLATE } else { BLOCK_STONE }
}

#[derive(Clone, Copy, PartialEq)]
enum Cave {
    Solid,
    Carved,
}

fn cave_at(wx: i32, wy: i32, wz: i32) -> Cave {
    let (x, y, z) = (wx as f32, wy as f32, wz as f32);
    let a = value_noise_3d(x / 22.0, y / 14.0, z / 22.0, 71);
    let b = value_noise_3d(x / 22.0 + 100.0, y / 14.0, z / 22.0 + 100.0, 72);
    if (a - 0.5).abs() < 0.05 && (b - 0.5).abs() < 0.05 {
        return Cave::Carved;
    }
    let c = value_noise_3d(x / 40.0, y / 24.0, z / 40.0, 73);
    if c > 0.78 && wy < 40 {
        return Cave::Carved;
    }
    Cave::Solid
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Biome {
    Plains,
    Forest,
    Desert,
    SnowyTaiga,
}

impl Biome {
    pub fn bedrock_id(self) -> i32 {
        match self {
            Biome::Plains => 1,
            Biome::Desert => 2,
            Biome::Forest => 4,
            Biome::SnowyTaiga => 12,
        }
    }
}

pub fn biome_at(wx: i32, wz: i32) -> Biome {
    let fx = wx as f32;
    let fz = wz as f32;
    let temp = fbm_2d(fx / 420.0, fz / 420.0, 2, 201);
    let humid = fbm_2d(fx / 420.0, fz / 420.0, 2, 307);
    if temp > 0.62 && humid < 0.50 {
        Biome::Desert
    } else if temp < 0.36 {
        Biome::SnowyTaiga
    } else if humid > 0.54 {
        Biome::Forest
    } else {
        Biome::Plains
    }
}

/// Natural clustered ore veins using 4x4x4 cell centers.
fn ore_at(wx: i32, wy: i32, wz: i32, deep: bool) -> Option<u32> {
    let (cx, cy, cz) = (wx >> 2, wy >> 2, wz >> 2);
    let r = hash3(cx, cy, cz, 991) % 1000;
    let lx = (wx & 3) as i32;
    let ly = (wy & 3) as i32;
    let lz = (wz & 3) as i32;
    let ox = (hash3(cx, cy, cz, 992) & 1) as i32 + 1;
    let oy = (hash3(cx, cy, cz, 993) & 1) as i32 + 1;
    let oz = (hash3(cx, cy, cz, 994) & 1) as i32 + 1;
    let dist2 = (lx - ox) * (lx - ox) + (ly - oy) * (ly - oy) + (lz - oz) * (lz - oz);
    if dist2 > 2 {
        return None;
    }
    let pick = |normal: u32, deepv: u32| Some(if deep { deepv } else { normal });
    if (0..=128).contains(&wy) && r < 48 {
        return pick(BLOCK_COAL_ORE, BLOCK_DEEPSLATE_COAL_ORE);
    }
    if (-24..=56).contains(&wy) && (50..88).contains(&r) {
        return pick(BLOCK_IRON_ORE, BLOCK_DEEPSLATE_IRON_ORE);
    }
    if (-16..=96).contains(&wy) && (90..118).contains(&r) {
        return pick(BLOCK_COPPER_ORE, BLOCK_DEEPSLATE_COPPER_ORE);
    }
    if (-48..=30).contains(&wy) && (120..134).contains(&r) {
        return pick(BLOCK_GOLD_ORE, BLOCK_DEEPSLATE_GOLD_ORE);
    }
    if (-60..=14).contains(&wy) && (136..152).contains(&r) {
        return pick(BLOCK_REDSTONE_ORE, BLOCK_DEEPSLATE_REDSTONE_ORE);
    }
    if (-60..=28).contains(&wy) && (154..164).contains(&r) {
        return pick(BLOCK_LAPIS_ORE, BLOCK_DEEPSLATE_LAPIS_ORE);
    }
    if (-60..=14).contains(&wy) && (166..174).contains(&r) && dist2 <= 1 {
        return pick(BLOCK_DIAMOND_ORE, BLOCK_DEEPSLATE_DIAMOND_ORE);
    }
    None
}

fn is_tree_origin(tx: i32, tz: i32, th: i32) -> bool {
    if th < 63 {
        return false;
    }
    let b = biome_at(tx, tz);
    let chance = match b {
        Biome::Forest => 24,
        Biome::SnowyTaiga => 16,
        Biome::Plains => 6,
        Biome::Desert => 0,
    };
    chance > 0 && (hash3(tx, 0, tz, 555) % 1000) < chance
}

static CHUNK_CACHE: OnceLock<RwLock<HashMap<(i32, i32), Vec<u8>>>> = OnceLock::new();

/// Generates a natural overworld chunk: fractal terrain, oceans, beaches, caves, ores,
/// bedrock/deepslate, oak trees, grass and flowers (cached for zero-CPU re-reads).
pub fn encode_world_chunk(chunk_x: i32, chunk_z: i32) -> (u16, Vec<u8>) {
    let cache = CHUNK_CACHE.get_or_init(|| RwLock::new(HashMap::new()));
    if let Ok(guard) = cache.read() {
        if let Some(cached) = guard.get(&(chunk_x, chunk_z)) {
            return (58, cached.clone());
        }
    }
    let mut writer = Vec::new();
    let dimension = 0i32; // Overworld
    let sub_chunk_count = 24u32; // -4..20 (-64 to 320)

    write_var_int(&mut writer, chunk_x);
    write_var_int(&mut writer, chunk_z);
    write_var_int(&mut writer, dimension);
    write_var_uint(&mut writer, sub_chunk_count);
    writer.push(0); // sub-chunk request limit: false
    writer.push(0); // cache_enabled: false
    write_var_uint(&mut writer, 0); // blob count = 0

    let mut sections = vec![[BLOCK_AIR; 4096]; 24];
    let mut set = |lx: i32, wy: i32, lz: i32, id: u32, only_air: bool| {
        if !(-64..320).contains(&wy) {
            return;
        }
        let sec = ((wy + 64) >> 4) as usize;
        let ly = (wy + 64) & 15;
        let idx = subchunk_idx(lx, ly, lz);
        if only_air && sections[sec][idx] != BLOCK_AIR {
            return;
        }
        sections[sec][idx] = id;
    };

    for lx in 0..16 {
        for lz in 0..16 {
            let wx = chunk_x * 16 + lx;
            let wz = chunk_z * 16 + lz;
            let h = natural_surface_height(wx, wz);
            let biome = biome_at(wx, wz);
            let beach = h <= SEA_LEVEL + 1;
            let top_water_floor_gravel = hash3(wx, 0, wz, 17) % 4 == 0;

            for wy in -64..=h {
                let id = if wy == -64 {
                    BLOCK_BEDROCK
                } else if wy < -59 && (hash3(wx, wy, wz, 5) % 5) as i32 > (wy + 64) {
                    BLOCK_BEDROCK
                } else if wy == h {
                    if beach {
                        if h < SEA_LEVEL && top_water_floor_gravel {
                            BLOCK_GRAVEL
                        } else if h < SEA_LEVEL && hash3(wx, 1, wz, 18) % 8 == 0 {
                            BLOCK_CLAY
                        } else {
                            BLOCK_SAND
                        }
                    } else {
                        match biome {
                            Biome::Desert => BLOCK_SAND,
                            Biome::SnowyTaiga => BLOCK_SNOW,
                            Biome::Plains | Biome::Forest => BLOCK_GRASS,
                        }
                    }
                } else if wy >= h - 3 {
                    if beach {
                        BLOCK_SAND
                    } else {
                        match biome {
                            Biome::Desert => BLOCK_SANDSTONE,
                            _ => BLOCK_DIRT,
                        }
                    }
                } else {
                    let deep = wy < 0 || (wy < 8 && hash3(wx, wy, wz, 9) % 8 < (8 - wy) as u32);
                    if wy > -60 && wy < h - 6 && cave_at(wx, wy, wz) == Cave::Carved {
                        if wy < -54 { BLOCK_LAVA } else { BLOCK_AIR }
                    } else if let Some(ore) = ore_at(wx, wy, wz, deep) {
                        ore
                    } else if deep {
                        BLOCK_DEEPSLATE
                    } else {
                        BLOCK_STONE
                    }
                };
                if id != BLOCK_AIR {
                    set(lx, wy, lz, id, false);
                }
            }

            // Oceans / lakes (frozen surface in SnowyTaiga)
            if h < SEA_LEVEL {
                for wy in (h + 1)..=SEA_LEVEL {
                    let fluid = if wy == SEA_LEVEL && biome == Biome::SnowyTaiga {
                        BLOCK_ICE
                    } else {
                        BLOCK_WATER
                    };
                    set(lx, wy, lz, fluid, true);
                }
            }

            // Surface vegetation (grass, flowers, desert cactus)
            if !beach {
                let r = hash3(wx, 1, wz, 321) % 100;
                match biome {
                    Biome::Desert => {
                        if r == 0 && (wx & 1) == 0 && (wz & 1) == 0 {
                            let ch = 2 + (hash3(wx, 4, wz, 323) % 2) as i32;
                            for dy in 1..=ch {
                                set(lx, h + dy, lz, BLOCK_CACTUS, true);
                            }
                        }
                    }
                    Biome::Plains | Biome::Forest => {
                        if r < 9 {
                            set(lx, h + 1, lz, BLOCK_SHORT_GRASS, true);
                        } else if r < 11 {
                            let f = if hash3(wx, 2, wz, 322) & 1 == 0 { BLOCK_POPPY } else { BLOCK_DANDELION };
                            set(lx, h + 1, lz, f, true);
                        }
                    }
                    Biome::SnowyTaiga => {}
                }
            }
        }
    }

    // Biome-aware trees (Oak, Birch, Spruce) crossing chunk borders cleanly
    for tx in (chunk_x * 16 - 2)..(chunk_x * 16 + 18) {
        for tz in (chunk_z * 16 - 2)..(chunk_z * 16 + 18) {
            let th = natural_surface_height(tx, tz);
            if !is_tree_origin(tx, tz, th) {
                continue;
            }
            let biome = biome_at(tx, tz);
            let (log_id, leaf_id, trunk) = match biome {
                Biome::SnowyTaiga => (BLOCK_SPRUCE_LOG, BLOCK_SPRUCE_LEAVES, 5 + (hash3(tx, 3, tz, 556) % 3) as i32),
                Biome::Forest if hash3(tx, 5, tz, 558) % 3 == 0 => {
                    (BLOCK_BIRCH_LOG, BLOCK_BIRCH_LEAVES, 5 + (hash3(tx, 3, tz, 556) % 2) as i32)
                }
                _ => (BLOCK_OAK_WOOD, BLOCK_OAK_LEAVES, 4 + (hash3(tx, 3, tz, 556) % 3) as i32),
            };
            // Leaves (aligned properly to trunk top)
            for dy in (trunk - 2)..=(trunk + 1) {
                let radius: i32 = if dy >= trunk { 1 } else { 2 };
                for dx in -radius..=radius {
                    for dz in -radius..=radius {
                        if radius == 2 && dx.abs() == 2 && dz.abs() == 2 && hash3(tx + dx, dy, tz + dz, 557) & 1 == 0 {
                            continue;
                        }
                        if dy == trunk + 1 && dx.abs() == 1 && dz.abs() == 1 {
                            continue;
                        }
                        let (lx, lz) = (tx + dx - chunk_x * 16, tz + dz - chunk_z * 16);
                        if (0..16).contains(&lx) && (0..16).contains(&lz) {
                            set(lx, th + dy, lz, leaf_id, true);
                        }
                    }
                }
            }
            // Trunk
            let (lx, lz) = (tx - chunk_x * 16, tz - chunk_z * 16);
            if (0..16).contains(&lx) && (0..16).contains(&lz) {
                for dy in 1..=trunk {
                    set(lx, th + dy, lz, log_id, false);
                }
            }
        }
    }

    let mut chunk_data = Vec::new();
    for (i, blocks) in sections.iter().enumerate() {
        let y_section = (i as i8) - 4;
        chunk_data.extend_from_slice(&[SUBCHUNK_VERSION, 1, y_section as u8]);
        write_subchunk_from_blocks(&mut chunk_data, blocks);
    }

    // 24 Biome sections using chunk center biome ID
    let center_biome_id = biome_at(chunk_x * 16 + 8, chunk_z * 16 + 8).bedrock_id();
    for _ in 0..24 {
        chunk_data.push(1);
        write_var_int(&mut chunk_data, center_biome_id);
    }

    // Border block count = 0
    chunk_data.push(0);

    write_var_uint(&mut writer, chunk_data.len() as u32);
    writer.extend_from_slice(&chunk_data);
    writer.push(0); // client_biome_update: false

    if let Ok(mut guard) = cache.write() {
        if guard.len() >= 512 {
            guard.clear();
        }
        guard.insert((chunk_x, chunk_z), writer.clone());
    }

    (58, writer)
}


/// Generates a Nether dimension chunk (Dimension ID = 1) with Netherrack, Lava lakes, Glowstone ceiling, and Bedrock.
pub fn encode_nether_chunk(chunk_x: i32, chunk_z: i32) -> (u16, Vec<u8>) {
    let mut writer = Vec::new();
    let dimension = 1i32; // Nether
    let sub_chunk_count = 8u32; // Y = 0..128 (8 sections)

    write_var_int(&mut writer, chunk_x);
    write_var_int(&mut writer, chunk_z);
    write_var_int(&mut writer, dimension);
    write_var_uint(&mut writer, sub_chunk_count);
    writer.push(0);
    writer.push(0);
    write_var_uint(&mut writer, 0);

    let mut chunk_data = Vec::new();
    for y_sec in 0..8 {
        chunk_data.extend_from_slice(&[SUBCHUNK_VERSION, 1, y_sec as u8]);
        if y_sec == 0 {
            // Bedrock floor & Lava lake (Y = 0..31)
            let mut blocks = [BLOCK_NETHERRACK; 4096];
            for lx in 0..16 {
                for lz in 0..16 {
                    blocks[subchunk_idx(lx, 0, lz)] = BLOCK_BEDROCK;
                    for ly in 1..=4 {
                        blocks[subchunk_idx(lx, ly, lz)] = BLOCK_LAVA;
                    }
                }
            }
            write_subchunk_from_blocks(&mut chunk_data, &blocks);
        } else if y_sec == 7 {
            // Bedrock ceiling & Glowstone stalactites
            let mut blocks = [BLOCK_NETHERRACK; 4096];
            for lx in 0..16 {
                for lz in 0..16 {
                    blocks[subchunk_idx(lx, 15, lz)] = BLOCK_BEDROCK;
                    if (lx + lz) % 5 == 0 {
                        blocks[subchunk_idx(lx, 14, lz)] = BLOCK_GLOWSTONE;
                        blocks[subchunk_idx(lx, 13, lz)] = BLOCK_GLOWSTONE;
                    }
                }
            }
            write_subchunk_from_blocks(&mut chunk_data, &blocks);
        } else if y_sec == 2 || y_sec == 3 || y_sec == 4 {
            // Open cavern air in middle Nether
            write_single_block_storage(&mut chunk_data, BLOCK_AIR);
        } else {
            // Solid Netherrack
            write_single_block_storage(&mut chunk_data, BLOCK_NETHERRACK);
        }
    }

    // Biomes (Nether Wastes = 8)
    for _ in 0..8 {
        chunk_data.push(1);
        write_var_int(&mut chunk_data, 8);
    }
    chunk_data.push(0);

    write_var_uint(&mut writer, chunk_data.len() as u32);
    writer.extend_from_slice(&chunk_data);
    writer.push(0);
    (58, writer)
}

/// Generates The End dimension chunk (Dimension ID = 2) with End Stone main island and void.
pub fn encode_the_end_chunk(chunk_x: i32, chunk_z: i32) -> (u16, Vec<u8>) {
    let mut writer = Vec::new();
    let dimension = 2i32; // The End
    let sub_chunk_count = 16u32; // Y = 0..256

    write_var_int(&mut writer, chunk_x);
    write_var_int(&mut writer, chunk_z);
    write_var_int(&mut writer, dimension);
    write_var_uint(&mut writer, sub_chunk_count);
    writer.push(0);
    writer.push(0);
    write_var_uint(&mut writer, 0);

    let mut chunk_data = Vec::new();
    let dist_from_center_sq = chunk_x * chunk_x + chunk_z * chunk_z;
    let is_center_island = dist_from_center_sq <= 16; // Central End Island (radius ~64 blocks)

    for y_sec in 0..16 {
        chunk_data.extend_from_slice(&[SUBCHUNK_VERSION, 1, y_sec as u8]);
        if is_center_island && (y_sec == 3 || y_sec == 4) {
            // End Stone floating island (Y = 48..79)
            let mut blocks = [BLOCK_END_STONE; 4096];
            // Center exit portal and obsidian pillar on main island
            if chunk_x == 0 && chunk_z == 0 && y_sec == 4 {
                for lx in 6..=10 {
                    for lz in 6..=10 {
                        blocks[subchunk_idx(lx, 0, lz)] = BLOCK_BEDROCK;
                        blocks[subchunk_idx(lx, 1, lz)] = BLOCK_END_PORTAL;
                    }
                }
            }
            write_subchunk_from_blocks(&mut chunk_data, &blocks);
        } else {
            // End Void
            write_single_block_storage(&mut chunk_data, BLOCK_AIR);
        }
    }

    // Biomes (The End = 9)
    for _ in 0..16 {
        chunk_data.push(1);
        write_var_int(&mut chunk_data, 9);
    }
    chunk_data.push(0);

    write_var_uint(&mut writer, chunk_data.len() as u32);
    writer.extend_from_slice(&chunk_data);
    writer.push(0);
    (58, writer)
}

/// Compatibility wrapper for encode_world_chunk
pub fn encode_lobby_chunk(chunk_x: i32, chunk_z: i32) -> (u16, Vec<u8>) {
    encode_world_chunk(chunk_x, chunk_z)
}
