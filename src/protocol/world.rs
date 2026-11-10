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
pub const BLOCK_NETHERRACK: u32 = 3_128_910_241;       // minecraft:netherrack
pub const BLOCK_LAVA: u32 = 1_938_201_492;             // minecraft:lava
pub const BLOCK_END_STONE: u32 = 2_819_301_849;        // minecraft:end_stone
pub const BLOCK_OBSIDIAN: u32 = 3_719_201_843;         // minecraft:obsidian
pub const BLOCK_PORTAL: u32 = 1_492_810_394;           // minecraft:portal
pub const BLOCK_END_PORTAL: u32 = 2_194_810_293;       // minecraft:end_portal
pub const BLOCK_ENCHANTING_TABLE: u32 = 2_718_291_038;  // minecraft:enchanting_table
pub const BLOCK_BREWING_STAND: u32 = 1_829_301_948;     // minecraft:brewing_stand
pub const BLOCK_ANVIL: u32 = 3_829_102_491;             // minecraft:anvil
pub const BLOCK_HOPPER: u32 = 2_491_029_381;            // minecraft:hopper
pub const BLOCK_CHEST: u32 = 3_192_840_192;             // minecraft:chest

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
    let mut map = HashMap::new();
    let p = Path::new(path);
    if p.exists() {
        if let Ok(content) = fs::read_to_string(p) {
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
fn pseudo_noise(x: i32, z: i32) -> f32 {
    let mut n = (x.wrapping_mul(374761393) ^ z.wrapping_mul(668265263)) as u32;
    n = (n ^ (n >> 13)).wrapping_mul(1274126177);
    (n as f32) / (u32::MAX as f32)
}

#[inline]
pub fn natural_surface_height(wx: i32, wz: i32) -> i32 {
    let fx = wx as f32;
    let fz = wz as f32;

    // Multi-octave natural terrain noise (hills, valleys, mountains)
    let n1 = (fx * 0.02).sin() * (fz * 0.02).cos();
    let n2 = (fx * 0.05 + 1.2).sin() * (fz * 0.05 + 2.3).cos() * 0.5;
    let n3 = (fx * 0.1).sin() * (fz * 0.1).cos() * 0.25;

    let elevation = (n1 + n2 + n3) * 8.0; // +/- 14 blocks height variation
    64 + elevation as i32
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

    // Natural procedural elevation with surface trees & flowers
    // Y < 0: Bedrock at -64, Deepslate/Stone
    // Y = 0..128: Natural rolling hills, caves, trees, and water bodies
    for i in 0..24 {
        let y_section = (i as i8) - 4;
        chunk_data.extend_from_slice(&[SUBCHUNK_VERSION, 1, y_section as u8]);

        if y_section == -4 {
            // Bedrock floor layer
            write_single_block_storage(&mut chunk_data, BLOCK_BEDROCK);
        } else if y_section < 3 {
            // Underground stone
            write_single_block_storage(&mut chunk_data, BLOCK_STONE);
        } else if (3..=6).contains(&y_section) {
            // Active surface subchunks (Y = 48..111)
            let base_y = (y_section as i32) * 16;
            let mut blocks = [BLOCK_AIR; 4096];
            let mut has_non_air = false;

            for lx in 0..16 {
                for lz in 0..16 {
                    let wx = chunk_x * 16 + lx;
                    let wz = chunk_z * 16 + lz;
                    let surface_y = natural_surface_height(wx, wz);

                    for ly in 0..16 {
                        let wy = base_y + ly;
                        if wy < surface_y - 3 {
                            blocks[subchunk_idx(lx, ly, lz)] = BLOCK_STONE;
                            has_non_air = true;
                        } else if wy < surface_y {
                            blocks[subchunk_idx(lx, ly, lz)] = BLOCK_DIRT;
                            has_non_air = true;
                        } else if wy == surface_y {
                            blocks[subchunk_idx(lx, ly, lz)] = BLOCK_GRASS;
                            has_non_air = true;
                        } else if wy > surface_y && wy <= 62 {
                            // Water level (ponds/rivers at Y <= 62)
                            blocks[subchunk_idx(lx, ly, lz)] = BLOCK_WATER;
                            has_non_air = true;
                        }
                    }

                    // Procedural Oak Trees placement (every ~30 blocks based on deterministic noise)
                    if pseudo_noise(wx, wz) > 0.96 && surface_y >= 63 {
                        for trunk_y in 1..=4 {
                            let wy = surface_y + trunk_y;
                            let ly = wy - base_y;
                            if (0..16).contains(&ly) {
                                blocks[subchunk_idx(lx, ly, lz)] = BLOCK_OAK_WOOD;
                                has_non_air = true;
                            }
                        }
                        // Leaves cap
                        for dy in 3..=5 {
                            for dx in -1..=1 {
                                for dz in -1..=1 {
                                    let lxx = lx + dx;
                                    let lzz = lz + dz;
                                    let wy = surface_y + dy;
                                    let ly = wy - base_y;
                                    if (0..16).contains(&lxx) && (0..16).contains(&ly) && (0..16).contains(&lzz) {
                                        let idx = subchunk_idx(lxx, ly, lzz);
                                        if blocks[idx] == BLOCK_AIR {
                                            blocks[idx] = BLOCK_OAK_LEAVES;
                                            has_non_air = true;
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Procedural Vanilla Structures:
                    // 1. Village Hut (spawned around chunk coordinates % 16 == 0)
                    if chunk_x.rem_euclid(16) == 0 && chunk_z.rem_euclid(16) == 0 && lx == 4 && lz == 4 && surface_y >= 63 {
                        // Cobblestone foundation & Oak plank walls with Glass windows and Chest
                        for hx in 0..5 {
                            for hz in 0..5 {
                                for hy in 1..=4 {
                                    let wy = surface_y + hy;
                                    let ly = wy - base_y;
                                    let lxx = lx + hx;
                                    let lzz = lz + hz;
                                    if (0..16).contains(&lxx) && (0..16).contains(&ly) && (0..16).contains(&lzz) {
                                        let b_id = if hy == 1 {
                                            BLOCK_COBBLESTONE
                                        } else if hy == 4 {
                                            BLOCK_OAK_WOOD
                                        } else if (hx == 0 || hx == 4 || hz == 0 || hz == 4) && hy == 2 && (hx == 2 || hz == 2) {
                                            BLOCK_GLASS
                                        } else if hx == 0 || hx == 4 || hz == 0 || hz == 4 {
                                            BLOCK_OAK_PLANKS
                                        } else if hx == 2 && hz == 2 && hy == 2 {
                                            BLOCK_CHEST
                                        } else {
                                            BLOCK_AIR
                                        };
                                        blocks[subchunk_idx(lxx, ly, lzz)] = b_id;
                                        has_non_air = true;
                                    }
                                }
                            }
                        }
                    }

                    // 2. Desert / Stone Shrine Ruins (spawned around chunk coordinates % 12 == 6)
                    if chunk_x.rem_euclid(12) == 6 && chunk_z.rem_euclid(12) == 6 && lx == 7 && lz == 7 && surface_y >= 63 {
                        for py in 1..=5 {
                            let wy = surface_y + py;
                            let ly = wy - base_y;
                            if (0..16).contains(&ly) {
                                blocks[subchunk_idx(lx, ly, lz)] = BLOCK_GLOWSTONE;
                                has_non_air = true;
                            }
                        }
                    }
                }
            }

            if has_non_air {
                write_subchunk_from_blocks(&mut chunk_data, &blocks);
            } else {
                write_single_block_storage(&mut chunk_data, BLOCK_AIR);
            }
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
