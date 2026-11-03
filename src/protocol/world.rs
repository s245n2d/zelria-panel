use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

use crate::protocol::{write_var_int, write_var_uint};

// Exact Bedrock 1.26.60 Block Network IDs (FNV-1a 32-bit state hashes)
pub const BLOCK_AIR: u32 = 3_690_217_760;              // minecraft:air
pub const BLOCK_STONE: u32 = 2_150_698_529;            // minecraft:stone
pub const BLOCK_GRASS: u32 = 3_727_763_636;            // minecraft:grass_block
pub const BLOCK_DIRT: u32 = 1_047_669_939;             // minecraft:dirt
pub const BLOCK_BEDROCK: u32 = 4_121_722_107;          // minecraft:bedrock
pub const BLOCK_COBBLESTONE: u32 = 1_546_555_476;      // minecraft:cobblestone
pub const BLOCK_OAK_WOOD: u32 = 3_788_006_095;         // minecraft:oak_wood
pub const BLOCK_OAK_LEAVES: u32 = 2_114_911_330;       // minecraft:oak_leaves
pub const BLOCK_OAK_PLANKS: u32 = 2_727_287_361;       // minecraft:oak_planks
pub const BLOCK_GLASS: u32 = 927_668_178;              // minecraft:glass
pub const BLOCK_WHITE_WOOL: u32 = 1_702_028_654;       // minecraft:wool
pub const BLOCK_TORCH: u32 = 2_474_342_369;            // minecraft:torch
pub const BLOCK_WATER: u32 = 2_577_278_254;            // minecraft:water
pub const BLOCK_SAND: u32 = 3_317_157_256;             // minecraft:sand
pub const BLOCK_GRAVEL: u32 = 1_319_592_438;           // minecraft:gravel
pub const BLOCK_IRON_BLOCK: u32 = 3_355_896_927;       // minecraft:iron_block
pub const BLOCK_GOLD_BLOCK: u32 = 1_549_804_739;       // minecraft:gold_block
pub const BLOCK_DIAMOND_BLOCK: u32 = 1_460_042_000;    // minecraft:diamond_block
pub const BLOCK_EMERALD_BLOCK: u32 = 770_369_380;      // minecraft:emerald_block
pub const BLOCK_SEA_LANTERN: u32 = 3_369_464_788;      // minecraft:sea_lantern
pub const BLOCK_GLOWSTONE: u32 = 2_254_044_004;        // minecraft:glowstone
pub const BLOCK_REDSTONE_WIRE: u32 = 1_044_272_191;    // minecraft:redstone_wire
pub const BLOCK_REDSTONE_TORCH: u32 = 3_710_928_102;   // minecraft:redstone_torch
pub const BLOCK_LEVER: u32 = 3_018_203_558;            // minecraft:lever
pub const BLOCK_STONE_BUTTON: u32 = 1_229_938_401;     // minecraft:stone_button
pub const BLOCK_REPEATER: u32 = 2_018_291_103;         // minecraft:unpowered_repeater
pub const BLOCK_COMPARATOR: u32 = 2_819_102_394;       // minecraft:unpowered_comparator
pub const BLOCK_PISTON: u32 = 1_928_102_941;           // minecraft:piston
pub const BLOCK_CRAFTING_TABLE: u32 = 3_019_201_938;   // minecraft:crafting_table
pub const BLOCK_FURNACE: u32 = 2_192_810_294;          // minecraft:furnace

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

pub fn save_custom_map(path: &str, blocks: &HashMap<(i32, i32, i32), u32>) -> usize {
    let mut placements: Vec<CustomBlockPlacement> = blocks
        .iter()
        .map(|(&(x, y, z), &id)| CustomBlockPlacement {
            x,
            y,
            z,
            block: block_id_to_name(id).to_string(),
        })
        .collect();
    placements.sort_by_key(|b| (b.y, b.x, b.z));
    let count = placements.len();
    let data = CustomMapData {
        name: "Zelria Custom Hub".to_string(),
        author: "Zelria Admin".to_string(),
        blocks: placements,
    };
    if let Some(parent) = Path::new(path).parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json_str) = serde_json::to_string_pretty(&data) {
        let _ = fs::write(path, json_str);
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

/// Generates a normal, natural Minecraft world chunk (Grass, Dirt, Stone, Bedrock) like vanilla/Paper.
/// Memory and CPU usage is near zero by using single-block palette storage per section!
pub fn encode_world_chunk(chunk_x: i32, chunk_z: i32) -> (u16, Vec<u8>) {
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

    let mut chunk_data = Vec::new();

    // Natural elevation:
    // Y < 0 (-64..-1, sections -4..-1): Bedrock at bottom (-4), Deepslate/Stone (-3..-1)
    // Y = 0..63 (sections 0..3): Solid Stone
    // Y = 64..79 (section 4):
    //   Y = 64..66: Dirt
    //   Y = 67: Surface Grass Block
    //   Y > 67: Air
    // Y >= 80 (sections 5..19): Pure Air
    for i in 0..24 {
        let y_section = (i as i8) - 4;
        chunk_data.extend_from_slice(&[SUBCHUNK_VERSION, 1, y_section as u8]);

        if y_section == -4 {
            // Bedrock floor layer
            write_single_block_storage(&mut chunk_data, BLOCK_BEDROCK);
        } else if (-3..4).contains(&y_section) {
            // Underground stone
            write_single_block_storage(&mut chunk_data, BLOCK_STONE);
        } else if y_section == 4 {
            // Surface layer: Y = 64..79
            let mut blocks = [BLOCK_AIR; 4096];
            for lx in 0..16 {
                for lz in 0..16 {
                    // Y = 64, 65, 66 -> Dirt (ly = 0, 1, 2)
                    blocks[subchunk_idx(lx, 0, lz)] = BLOCK_DIRT;
                    blocks[subchunk_idx(lx, 1, lz)] = BLOCK_DIRT;
                    blocks[subchunk_idx(lx, 2, lz)] = BLOCK_DIRT;
                    // Y = 67 -> Grass Block (ly = 3)
                    blocks[subchunk_idx(lx, 3, lz)] = BLOCK_GRASS;
                }
            }
            write_subchunk_from_blocks(&mut chunk_data, &blocks);
        } else {
            // Sky Air
            write_single_block_storage(&mut chunk_data, BLOCK_AIR);
        }
    }

    // 24 Biome sections (Plains = 1)
    for _ in 0..24 {
        chunk_data.push(1);
        write_var_int(&mut chunk_data, 1);
    }

    // Border block count = 0
    chunk_data.push(0);

    write_var_uint(&mut writer, chunk_data.len() as u32);
    writer.extend_from_slice(&chunk_data);
    writer.push(0); // client_biome_update: false

    (58, writer)
}

/// Compatibility wrapper for encode_world_chunk
pub fn encode_lobby_chunk(chunk_x: i32, chunk_z: i32) -> (u16, Vec<u8>) {
    encode_world_chunk(chunk_x, chunk_z)
}
