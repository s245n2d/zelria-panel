use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

use crate::protocol::{write_var_int, write_var_uint};

// Exact Bedrock 1.26.60 Block Network IDs (FNV-1a 32-bit state hashes)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GameWorld {
    Hub,
    TntRun,
    Spleef,
    Sumo,
}

impl GameWorld {
    pub fn name(&self) -> &'static str {
        match self {
            GameWorld::Hub => "Zelria Grand Hub",
            GameWorld::TntRun => "TNT Run Dimension",
            GameWorld::Spleef => "Spleef Ice Dome",
            GameWorld::Sumo => "Sumo Grand Coliseum",
        }
    }

    /// Client Bedrock dimension identifier for the world
    pub fn bedrock_dimension_id(&self) -> i32 {
        match self {
            GameWorld::Hub => 0,    // Overworld
            GameWorld::TntRun => 0, // Overworld (Sky World)
            GameWorld::Spleef => 0, // Overworld
            GameWorld::Sumo => 0,   // Overworld
        }
    }

    /// Default spawn position for the world's dedicated waiting lobby
    pub fn lobby_spawn(&self) -> (f32, f32, f32, f32) {
        match self {
            GameWorld::Hub => (0.5, 65.0, 0.5, 180.0),
            // TNT Run waiting lobby at Y=125, looking down at the arenas below
            GameWorld::TntRun => (0.5, 125.0, 0.5, 0.0),
            // Spleef waiting lounge at Y=120, looking at the ice dome
            GameWorld::Spleef => (0.5, 120.0, 0.5, 0.0),
            // Sumo grand bleachers lobby at Y=115
            GameWorld::Sumo => (0.5, 115.0, 0.5, 0.0),
        }
    }

    /// Arena combat spawn position
    pub fn arena_spawn(&self) -> (f32, f32, f32, f32) {
        match self {
            GameWorld::Hub => (0.5, 65.0, 0.5, 180.0),
            GameWorld::TntRun => (0.5, 100.0, 0.5, 0.0),
            GameWorld::Spleef => (0.5, 100.0, 0.5, 0.0),
            GameWorld::Sumo => (0.5, 100.0, 0.5, 0.0),
        }
    }
}

pub const BLOCK_AIR: u32 = 3_690_217_760;              // minecraft:air
pub const BLOCK_STONE: u32 = 2_150_698_529;            // minecraft:stone
pub const BLOCK_GRASS: u32 = 3_727_763_636;            // minecraft:grass_block
pub const BLOCK_BEDROCK: u32 = 4_121_722_107;          // minecraft:bedrock
pub const BLOCK_QUARTZ: u32 = 1_808_046_669;           // minecraft:quartz_block (pillar_axis=y)
pub const BLOCK_SEA_LANTERN: u32 = 3_369_464_788;      // minecraft:sea_lantern
pub const BLOCK_GOLD: u32 = 1_549_804_739;             // minecraft:gold_block
pub const BLOCK_DIAMOND: u32 = 1_460_042_000;          // minecraft:diamond_block
pub const BLOCK_EMERALD: u32 = 770_369_380;            // minecraft:emerald_block
pub const BLOCK_REDSTONE: u32 = 512_666_773;           // minecraft:redstone_block
pub const BLOCK_LAPIS: u32 = 78_929_077;               // minecraft:lapis_block
pub const BLOCK_IRON: u32 = 3_355_896_927;             // minecraft:iron_block
pub const BLOCK_GLOWSTONE: u32 = 2_254_044_004;        // minecraft:glowstone
pub const BLOCK_SNOW: u32 = 2_267_532_340;             // minecraft:snow
pub const BLOCK_PACKED_ICE: u32 = 445_316_843;         // minecraft:packed_ice
pub const BLOCK_BLUE_ICE: u32 = 4_060_150_725;         // minecraft:blue_ice
pub const BLOCK_GLASS: u32 = 927_668_178;              // minecraft:glass
pub const BLOCK_OBSIDIAN: u32 = 2_781_850_042;         // minecraft:obsidian
pub const BLOCK_AMETHYST: u32 = 3_463_019_504;         // minecraft:amethyst_block
pub const BLOCK_WHITE_CONCRETE: u32 = 1_075_364_060;   // minecraft:white_concrete
pub const BLOCK_ORANGE_CONCRETE: u32 = 1_060_622_528;  // minecraft:orange_concrete
pub const BLOCK_YELLOW_CONCRETE: u32 = 3_703_221_190;  // minecraft:yellow_concrete
pub const BLOCK_LIME_CONCRETE: u32 = 2_830_558_173;    // minecraft:lime_concrete
pub const BLOCK_RED_CONCRETE: u32 = 2_680_631_980;     // minecraft:red_concrete
pub const BLOCK_BLACK_CONCRETE: u32 = 227_928_282;     // minecraft:black_concrete
pub const BLOCK_CYAN_CONCRETE: u32 = 4_237_724_443;    // minecraft:cyan_concrete
pub const BLOCK_PURPLE_CONCRETE: u32 = 2_550_368_812;  // minecraft:purple_concrete
pub const BLOCK_QUARTZ_BRICKS: u32 = 2_333_140_892;    // minecraft:quartz_bricks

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
        "bedrock" | "minecraft:bedrock" => Some(BLOCK_BEDROCK),
        "quartz" | "quartz_block" | "minecraft:quartz_block" => Some(BLOCK_QUARTZ),
        "quartz_bricks" | "minecraft:quartz_bricks" => Some(BLOCK_QUARTZ_BRICKS),
        "sea_lantern" | "lantern" | "minecraft:sea_lantern" => Some(BLOCK_SEA_LANTERN),
        "gold" | "gold_block" | "minecraft:gold_block" => Some(BLOCK_GOLD),
        "diamond" | "diamond_block" | "minecraft:diamond_block" => Some(BLOCK_DIAMOND),
        "emerald" | "emerald_block" | "minecraft:emerald_block" => Some(BLOCK_EMERALD),
        "redstone" | "redstone_block" | "minecraft:redstone_block" => Some(BLOCK_REDSTONE),
        "lapis" | "lapis_block" | "minecraft:lapis_block" => Some(BLOCK_LAPIS),
        "iron" | "iron_block" | "minecraft:iron_block" => Some(BLOCK_IRON),
        "glowstone" | "minecraft:glowstone" => Some(BLOCK_GLOWSTONE),
        "snow" | "minecraft:snow" => Some(BLOCK_SNOW),
        "ice" | "packed_ice" | "minecraft:packed_ice" => Some(BLOCK_PACKED_ICE),
        "blue_ice" | "minecraft:blue_ice" => Some(BLOCK_BLUE_ICE),
        "glass" | "minecraft:glass" => Some(BLOCK_GLASS),
        "obsidian" | "minecraft:obsidian" => Some(BLOCK_OBSIDIAN),
        "amethyst" | "amethyst_block" | "minecraft:amethyst_block" => Some(BLOCK_AMETHYST),
        "white" | "white_concrete" => Some(BLOCK_WHITE_CONCRETE),
        "orange" | "orange_concrete" => Some(BLOCK_ORANGE_CONCRETE),
        "yellow" | "yellow_concrete" => Some(BLOCK_YELLOW_CONCRETE),
        "lime" | "lime_concrete" => Some(BLOCK_LIME_CONCRETE),
        "red" | "red_concrete" => Some(BLOCK_RED_CONCRETE),
        "black" | "black_concrete" => Some(BLOCK_BLACK_CONCRETE),
        "cyan" | "cyan_concrete" => Some(BLOCK_CYAN_CONCRETE),
        "purple" | "purple_concrete" => Some(BLOCK_PURPLE_CONCRETE),
        _ => None,
    }
}

pub fn block_id_to_name(id: u32) -> &'static str {
    match id {
        BLOCK_AIR => "air",
        BLOCK_STONE => "stone",
        BLOCK_GRASS => "grass_block",
        BLOCK_BEDROCK => "bedrock",
        BLOCK_QUARTZ => "quartz_block",
        BLOCK_QUARTZ_BRICKS => "quartz_bricks",
        BLOCK_SEA_LANTERN => "sea_lantern",
        BLOCK_GOLD => "gold_block",
        BLOCK_DIAMOND => "diamond_block",
        BLOCK_EMERALD => "emerald_block",
        BLOCK_REDSTONE => "redstone_block",
        BLOCK_LAPIS => "lapis_block",
        BLOCK_IRON => "iron_block",
        BLOCK_GLOWSTONE => "glowstone",
        BLOCK_SNOW => "snow",
        BLOCK_PACKED_ICE => "packed_ice",
        BLOCK_BLUE_ICE => "blue_ice",
        BLOCK_GLASS => "glass",
        BLOCK_OBSIDIAN => "obsidian",
        BLOCK_AMETHYST => "amethyst_block",
        BLOCK_WHITE_CONCRETE => "white_concrete",
        BLOCK_ORANGE_CONCRETE => "orange_concrete",
        BLOCK_YELLOW_CONCRETE => "yellow_concrete",
        BLOCK_LIME_CONCRETE => "lime_concrete",
        BLOCK_RED_CONCRETE => "red_concrete",
        BLOCK_BLACK_CONCRETE => "black_concrete",
        BLOCK_CYAN_CONCRETE => "cyan_concrete",
        BLOCK_PURPLE_CONCRETE => "purple_concrete",
        _ => "quartz_block",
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

/// Populates the Grand Zelria Hub & Sky Arenas into a 16x16x16 subchunk.
fn build_grand_hub_subchunk(chunk_x: i32, chunk_z: i32, y_section: i8) -> Option<[u32; 4096]> {
    if !(-4..=4).contains(&chunk_x) || !(-4..=4).contains(&chunk_z) {
        if y_section == 4 {
            let mut blocks = [BLOCK_AIR; 4096];
            for lx in 0..16 {
                for lz in 0..16 {
                    blocks[subchunk_idx(lx, 0, lz)] = BLOCK_GRASS;
                }
            }
            return Some(blocks);
        }
        return None;
    }

    if y_section != 4 && y_section != 6 {
        return None;
    }

    let y_base = (y_section as i32) * 16;
    let mut blocks = [BLOCK_AIR; 4096];

    // --- Y_SECTION 4: Y = 64..79 (Grand Hub Plaza, Portals, Dome, Parkour) ---
    if y_section == 4 {
        for lx in 0..16 {
            for lz in 0..16 {
                let wx = chunk_x * 16 + lx;
                let wz = chunk_z * 16 + lz;
                let dist_sq = wx * wx + wz * wz;

                // 1. Main Floor at Y = 64
                let floor = if dist_sq <= 4 {
                    BLOCK_SEA_LANTERN
                } else if dist_sq <= 16 {
                    BLOCK_GOLD
                } else if dist_sq <= 49 {
                    if (wx + wz) % 2 == 0 {
                        BLOCK_QUARTZ
                    } else {
                        BLOCK_CYAN_CONCRETE
                    }
                } else if wx.abs() <= 2 && (-19..=-7).contains(&wz) {
                    // North Red Carpet to TNT Run Portal
                    if wx == 0 {
                        BLOCK_GOLD
                    } else {
                        BLOCK_RED_CONCRETE
                    }
                } else if wz.abs() <= 2 && (7..=19).contains(&wx) {
                    // East Aqua Carpet to Spleef Portal
                    if wz == 0 {
                        BLOCK_SEA_LANTERN
                    } else {
                        BLOCK_CYAN_CONCRETE
                    }
                } else if wz.abs() <= 2 && (-19..=-7).contains(&wx) {
                    // West Orange Carpet to Sumo Portal
                    if wz == 0 {
                        BLOCK_GOLD
                    } else {
                        BLOCK_ORANGE_CONCRETE
                    }
                } else if wx.abs() <= 2 && (7..=15).contains(&wz) {
                    // South Emerald Carpet to Parkour Start
                    if wx == 0 {
                        BLOCK_EMERALD
                    } else {
                        BLOCK_LIME_CONCRETE
                    }
                } else if dist_sq <= 961 {
                    // Circular Grand Plaza (Radius 31)
                    if dist_sq >= 841 {
                        // Outer Ornate Rim (Radius 29..31)
                        BLOCK_QUARTZ_BRICKS
                    } else if wx % 8 == 0 || wz % 8 == 0 {
                        BLOCK_SEA_LANTERN
                    } else if (wx.abs() + wz.abs()) % 12 == 0 {
                        BLOCK_DIAMOND
                    } else {
                        BLOCK_QUARTZ
                    }
                } else {
                    BLOCK_GRASS
                };
                blocks[subchunk_idx(lx, 0, lz)] = floor;

                // Outer Plaza Perimeter Fence / Pillars (Radius 30..31)
                if (900..=961).contains(&dist_sq) {
                    blocks[subchunk_idx(lx, 1, lz)] = BLOCK_QUARTZ_BRICKS;
                    if wx % 6 == 0 || wz % 6 == 0 {
                        for wy in 65..=69 {
                            set_if_in_chunk(&mut blocks, chunk_x, chunk_z, y_base, wx, wy, wz, BLOCK_QUARTZ);
                        }
                        set_if_in_chunk(&mut blocks, chunk_x, chunk_z, y_base, wx, 70, wz, BLOCK_SEA_LANTERN);
                    }
                }
            }
        }

        // 2. Central Spawn Temple Pillars & Glass Canopy
        let temple_pillars = [
            (6, 6),
            (-6, 6),
            (6, -6),
            (-6, -6),
            (9, 0),
            (-9, 0),
            (0, 9),
            (0, -9),
        ];
        for (px, pz) in temple_pillars {
            for wy in 65..=72 {
                let blk = if wy == 65 || wy == 72 {
                    BLOCK_GOLD
                } else if wy == 69 {
                    BLOCK_SEA_LANTERN
                } else {
                    BLOCK_QUARTZ
                };
                set_if_in_chunk(&mut blocks, chunk_x, chunk_z, y_base, px, wy, pz, blk);
            }
        }

        // Temple Halo Ring at Y = 73 (radius 8..9)
        for wx in -9..=9 {
            for wz in -9..=9 {
                let d2 = wx * wx + wz * wz;
                if (60..=85).contains(&d2) {
                    set_if_in_chunk(&mut blocks, chunk_x, chunk_z, y_base, wx, 73, wz, BLOCK_GOLD);
                } else if d2 < 60 && (d2 % 7 == 0) {
                    set_if_in_chunk(&mut blocks, chunk_x, chunk_z, y_base, wx, 74, wz, BLOCK_GLASS);
                }
            }
        }

        // 3. THREE MINIGAME PORTAL ARCHWAYS
        // (A) North Portal: TNT Run at Z = -18, X = -3..=3
        for px in -3..=3 {
            for pz in -20..=-16 {
                set_if_in_chunk(&mut blocks, chunk_x, chunk_z, y_base, px, 64, pz, BLOCK_REDSTONE);
            }
            for wy in 65..=71 {
                if px == -3 || px == 3 || wy == 71 {
                    let b = if (wy + px).rem_euclid(2) == 0 {
                        BLOCK_RED_CONCRETE
                    } else {
                        BLOCK_GOLD
                    };
                    set_if_in_chunk(&mut blocks, chunk_x, chunk_z, y_base, px, wy, -19, b);
                } else if (-2..=2).contains(&px) && (65..=70).contains(&wy) {
                    // Glowing portal backdrop at Z = -20
                    set_if_in_chunk(
                        &mut blocks,
                        chunk_x,
                        chunk_z,
                        y_base,
                        px,
                        wy,
                        -20,
                        BLOCK_SEA_LANTERN,
                    );
                }
            }
        }

        // (B) East Portal: Spleef at X = 18, Z = -3..=3
        for pz in -3..=3 {
            for px in 16..=20 {
                set_if_in_chunk(&mut blocks, chunk_x, chunk_z, y_base, px, 64, pz, BLOCK_DIAMOND);
            }
            for wy in 65..=71 {
                if pz == -3 || pz == 3 || wy == 71 {
                    let b = if (wy + pz).rem_euclid(2) == 0 {
                        BLOCK_CYAN_CONCRETE
                    } else {
                        BLOCK_SNOW
                    };
                    set_if_in_chunk(&mut blocks, chunk_x, chunk_z, y_base, 19, wy, pz, b);
                } else if (-2..=2).contains(&pz) && (65..=70).contains(&wy) {
                    set_if_in_chunk(
                        &mut blocks,
                        chunk_x,
                        chunk_z,
                        y_base,
                        20,
                        wy,
                        pz,
                        BLOCK_SEA_LANTERN,
                    );
                }
            }
        }

        // (C) West Portal: Sumo Knockback at X = -18, Z = -3..=3
        for pz in -3..=3 {
            for px in -20..=-16 {
                set_if_in_chunk(&mut blocks, chunk_x, chunk_z, y_base, px, 64, pz, BLOCK_GOLD);
            }
            for wy in 65..=71 {
                if pz == -3 || pz == 3 || wy == 71 {
                    let b = if (wy + pz).rem_euclid(2) == 0 {
                        BLOCK_ORANGE_CONCRETE
                    } else {
                        BLOCK_GOLD
                    };
                    set_if_in_chunk(&mut blocks, chunk_x, chunk_z, y_base, -19, wy, pz, b);
                } else if (-2..=2).contains(&pz) && (65..=70).contains(&wy) {
                    set_if_in_chunk(
                        &mut blocks,
                        chunk_x,
                        chunk_z,
                        y_base,
                        -20,
                        wy,
                        pz,
                        BLOCK_GLOWSTONE,
                    );
                }
            }
        }

        // 4. HUB PARKOUR COURSE (Spiraling from South (0, 65, 13) up to Goal Crown at (0, 77, 25))
        let parkour_steps: &[(i32, i32, i32, u32)] = &[
            (0, 65, 13, BLOCK_EMERALD),
            (3, 66, 15, BLOCK_LIME_CONCRETE),
            (6, 67, 17, BLOCK_LIME_CONCRETE),
            (9, 68, 15, BLOCK_GOLD),
            (11, 69, 12, BLOCK_CYAN_CONCRETE),
            (13, 70, 9, BLOCK_CYAN_CONCRETE),
            (11, 71, 6, BLOCK_DIAMOND),
            (8, 72, 8, BLOCK_PURPLE_CONCRETE),
            (5, 73, 11, BLOCK_PURPLE_CONCRETE),
            (2, 74, 14, BLOCK_GOLD),
            (-1, 75, 17, BLOCK_ORANGE_CONCRETE),
            (-1, 76, 21, BLOCK_ORANGE_CONCRETE),
        ];
        for &(px, py, pz, blk) in parkour_steps {
            set_if_in_chunk(&mut blocks, chunk_x, chunk_z, y_base, px, py, pz, blk);
            // Add a glowing core under every 3rd platform
            set_if_in_chunk(
                &mut blocks,
                chunk_x,
                chunk_z,
                y_base,
                px,
                py - 1,
                pz,
                BLOCK_SEA_LANTERN,
            );
        }

        // Parkour Goal Platform at (X: -2..=2, Y: 77, Z: 23..=27)
        for gx in -2i32..=2i32 {
            for gz in 23i32..=27i32 {
                let b = if gx == 0 && gz == 25 {
                    BLOCK_EMERALD
                } else if gx.abs() == 2 || (gz - 25).abs() == 2 {
                    BLOCK_GOLD
                } else {
                    BLOCK_SEA_LANTERN
                };
                set_if_in_chunk(&mut blocks, chunk_x, chunk_z, y_base, gx, 77, gz, b);
            }
        }
    }

    // --- Y_SECTION 6: Y = 96..111 (Sky Minigame Arenas at Y = 100) ---
    if y_section == 6 {
        // 1. TNT Run Arena centered at (0, 100, 0), radius 11
        for wx in -11i32..=11i32 {
            for wz in -11i32..=11i32 {
                let d2 = wx * wx + wz * wz;
                if d2 <= 121 {
                    let b = if d2 >= 100 {
                        BLOCK_RED_CONCRETE
                    } else if (wx + wz).rem_euclid(2) == 0 {
                        BLOCK_GOLD
                    } else {
                        BLOCK_YELLOW_CONCRETE
                    };
                    set_if_in_chunk(&mut blocks, chunk_x, chunk_z, y_base, wx, 100, wz, b);
                }
                // Glass spectator ring at Y=104
                if (110..=121).contains(&d2) {
                    set_if_in_chunk(&mut blocks, chunk_x, chunk_z, y_base, wx, 104, wz, BLOCK_SEA_LANTERN);
                }
            }
        }

        // 2. Spleef Arena centered at (38, 100, 0), radius 11
        for wx in 27..=49 {
            for wz in -11..=11 {
                let dx = wx - 38;
                let d2 = dx * dx + wz * wz;
                if d2 <= 121 {
                    let b = if d2 >= 100 {
                        BLOCK_DIAMOND
                    } else {
                        BLOCK_SNOW
                    };
                    set_if_in_chunk(&mut blocks, chunk_x, chunk_z, y_base, wx, 100, wz, b);
                }
            }
        }

        // 3. Sumo Knockback Ring centered at (-38, 100, 0), radius 7
        for wx in -45..=-31 {
            for wz in -7..=7 {
                let dx = wx + 38;
                let d2 = dx * dx + wz * wz;
                if d2 <= 49 {
                    let b = if d2 >= 36 {
                        BLOCK_RED_CONCRETE
                    } else if d2 <= 4 {
                        BLOCK_SEA_LANTERN
                    } else {
                        BLOCK_GOLD
                    };
                    set_if_in_chunk(&mut blocks, chunk_x, chunk_z, y_base, wx, 100, wz, b);
                }
            }
        }
    }

    Some(blocks)
}

/// Populates the dedicated TNT Run World:
/// - Dedicated Floating Lobby Platform at Y=125 (Glass floor, quartz walls, portal back to Hub, game launch button)
/// - Top Floor TNT Run Arena at Y=100 (Radius 14)
/// - Mid Floor TNT Run Arena at Y=85 (Radius 16)
/// - Bottom Floor TNT Run Arena at Y=70 (Radius 18)
fn build_tntrun_world_subchunk(chunk_x: i32, chunk_z: i32, y_section: i8) -> Option<[u32; 4096]> {
    if !(-3..=3).contains(&chunk_x) || !(-3..=3).contains(&chunk_z) {
        return None;
    }

    let y_base = (y_section as i32) * 16;
    let mut blocks = [BLOCK_AIR; 4096];
    let mut modified = false;

    // Section 7: Y = 112..127 -> Dedicated Waiting Lobby at Y=124..127
    if y_section == 7 {
        for lx in 0..16 {
            for lz in 0..16 {
                let wx = chunk_x * 16 + lx;
                let wz = chunk_z * 16 + lz;
                let dist_sq = wx * wx + wz * wz;

                // Lobby Floor at Y=124: 17x17 circular platform with viewing glass center
                if dist_sq <= 81 {
                    let b = if dist_sq <= 16 {
                        BLOCK_GLASS // Look down at the arena below!
                    } else if dist_sq >= 64 {
                        BLOCK_RED_CONCRETE
                    } else if (wx + wz).rem_euclid(2) == 0 {
                        BLOCK_QUARTZ
                    } else {
                        BLOCK_GOLD
                    };
                    blocks[subchunk_idx(lx, 124 - y_base, lz)] = b;
                    modified = true;

                    // Protective glass railing at Y=125
                    if (72..=81).contains(&dist_sq) {
                        blocks[subchunk_idx(lx, 125 - y_base, lz)] = BLOCK_GLASS;
                        if dist_sq == 81 && (wx == 0 || wz == 0) {
                            blocks[subchunk_idx(lx, 126 - y_base, lz)] = BLOCK_SEA_LANTERN;
                        }
                    }
                }
            }
        }
    }

    // Section 6: Y = 96..111 -> Layer 1 (Top Arena) at Y=100 (Radius 14)
    if y_section == 6 {
        for lx in 0..16 {
            for lz in 0..16 {
                let wx = chunk_x * 16 + lx;
                let wz = chunk_z * 16 + lz;
                let dist_sq = wx * wx + wz * wz;
                if dist_sq <= 196 {
                    let b = if dist_sq >= 169 {
                        BLOCK_RED_CONCRETE
                    } else if (wx + wz).rem_euclid(2) == 0 {
                        BLOCK_GOLD
                    } else {
                        BLOCK_YELLOW_CONCRETE
                    };
                    blocks[subchunk_idx(lx, 100 - y_base, lz)] = b;
                    modified = true;
                }
            }
        }
    }

    // Section 5: Y = 80..95 -> Layer 2 (Mid Arena) at Y=85 (Radius 16)
    if y_section == 5 {
        for lx in 0..16 {
            for lz in 0..16 {
                let wx = chunk_x * 16 + lx;
                let wz = chunk_z * 16 + lz;
                let dist_sq = wx * wx + wz * wz;
                if dist_sq <= 256 {
                    let b = if dist_sq >= 225 {
                        BLOCK_ORANGE_CONCRETE
                    } else if (wx + wz).rem_euclid(2) == 0 {
                        BLOCK_RED_CONCRETE
                    } else {
                        BLOCK_QUARTZ
                    };
                    blocks[subchunk_idx(lx, 85 - y_base, lz)] = b;
                    modified = true;
                }
            }
        }
    }

    // Section 4: Y = 64..79 -> Layer 3 (Bottom Arena) at Y=70 (Radius 18)
    if y_section == 4 {
        for lx in 0..16 {
            for lz in 0..16 {
                let wx = chunk_x * 16 + lx;
                let wz = chunk_z * 16 + lz;
                let dist_sq = wx * wx + wz * wz;
                if dist_sq <= 324 {
                    let b = if dist_sq >= 289 {
                        BLOCK_OBSIDIAN
                    } else if (wx + wz).rem_euclid(2) == 0 {
                        BLOCK_PURPLE_CONCRETE
                    } else {
                        BLOCK_AMETHYST
                    };
                    blocks[subchunk_idx(lx, 70 - y_base, lz)] = b;
                    modified = true;
                }
            }
        }
    }

    if modified { Some(blocks) } else { None }
}

/// Populates the dedicated Spleef World:
/// - Dedicated Arctic Waiting Lounge at Y=120 (Packed ice, blue ice, quartz balcony, glass dome)
/// - Main Snow Spleef Arena at Y=100 (Radius 14)
/// - Lava Pit at Y=75 below the arena
fn build_spleef_world_subchunk(chunk_x: i32, chunk_z: i32, y_section: i8) -> Option<[u32; 4096]> {
    if !(-3..=3).contains(&chunk_x) || !(-3..=3).contains(&chunk_z) {
        return None;
    }

    let y_base = (y_section as i32) * 16;
    let mut blocks = [BLOCK_AIR; 4096];
    let mut modified = false;

    // Section 7: Y = 112..127 -> Dedicated Arctic Waiting Lounge at Y=119..123
    if y_section == 7 {
        for lx in 0..16 {
            for lz in 0..16 {
                let wx = chunk_x * 16 + lx;
                let wz = chunk_z * 16 + lz;
                let dist_sq = wx * wx + wz * wz;

                if dist_sq <= 81 {
                    let b = if dist_sq <= 16 {
                        BLOCK_BLUE_ICE
                    } else if dist_sq >= 64 {
                        BLOCK_PACKED_ICE
                    } else if (wx + wz).rem_euclid(2) == 0 {
                        BLOCK_QUARTZ
                    } else {
                        BLOCK_CYAN_CONCRETE
                    };
                    blocks[subchunk_idx(lx, 119 - y_base, lz)] = b;
                    modified = true;

                    // Quartz & Ice Balcony
                    if (72..=81).contains(&dist_sq) {
                        blocks[subchunk_idx(lx, 120 - y_base, lz)] = BLOCK_QUARTZ_BRICKS;
                        if dist_sq == 81 && (wx.abs() == 9 || wz.abs() == 9) {
                            blocks[subchunk_idx(lx, 121 - y_base, lz)] = BLOCK_SEA_LANTERN;
                        }
                    }
                }
            }
        }
    }

    // Section 6: Y = 96..111 -> Snow Arena at Y=100 (Radius 14)
    if y_section == 6 {
        for lx in 0..16 {
            for lz in 0..16 {
                let wx = chunk_x * 16 + lx;
                let wz = chunk_z * 16 + lz;
                let dist_sq = wx * wx + wz * wz;
                if dist_sq <= 196 {
                    let b = if dist_sq >= 169 {
                        BLOCK_DIAMOND
                    } else if wx.abs() <= 1 && wz.abs() <= 1 {
                        BLOCK_SEA_LANTERN
                    } else {
                        BLOCK_SNOW
                    };
                    blocks[subchunk_idx(lx, 100 - y_base, lz)] = b;
                    modified = true;
                }
            }
        }
    }

    // Section 4: Y = 64..79 -> Glowstone / Lava bottom at Y=75
    if y_section == 4 {
        for lx in 0..16 {
            for lz in 0..16 {
                let wx = chunk_x * 16 + lx;
                let wz = chunk_z * 16 + lz;
                let dist_sq = wx * wx + wz * wz;
                if dist_sq <= 225 {
                    blocks[subchunk_idx(lx, 75 - y_base, lz)] = BLOCK_GLOWSTONE;
                    modified = true;
                }
            }
        }
    }

    if modified { Some(blocks) } else { None }
}

/// Populates the dedicated Sumo World:
/// - Dedicated Coliseum Spectator Bleachers at Y=115
/// - Floating Central Combat Ring at Y=100 (Gold, Sea Lantern, Red Concrete border)
fn build_sumo_world_subchunk(chunk_x: i32, chunk_z: i32, y_section: i8) -> Option<[u32; 4096]> {
    if !(-3..=3).contains(&chunk_x) || !(-3..=3).contains(&chunk_z) {
        return None;
    }

    let y_base = (y_section as i32) * 16;
    let mut blocks = [BLOCK_AIR; 4096];
    let mut modified = false;

    // Section 7: Y = 112..127 -> Dedicated Grand Bleachers Lobby at Y=114..118
    if y_section == 7 {
        for lx in 0..16 {
            for lz in 0..16 {
                let wx = chunk_x * 16 + lx;
                let wz = chunk_z * 16 + lz;
                let dist_sq = wx * wx + wz * wz;

                if dist_sq <= 81 {
                    let b = if dist_sq <= 16 {
                        BLOCK_GOLD
                    } else if dist_sq >= 64 {
                        BLOCK_ORANGE_CONCRETE
                    } else if (wx + wz).rem_euclid(2) == 0 {
                        BLOCK_QUARTZ
                    } else {
                        BLOCK_RED_CONCRETE
                    };
                    blocks[subchunk_idx(lx, 114 - y_base, lz)] = b;
                    modified = true;

                    // Bleacher seating
                    if (72..=81).contains(&dist_sq) {
                        blocks[subchunk_idx(lx, 115 - y_base, lz)] = BLOCK_GOLD;
                        if dist_sq == 81 && (wx == 0 || wz == 0) {
                            blocks[subchunk_idx(lx, 116 - y_base, lz)] = BLOCK_SEA_LANTERN;
                        }
                    }
                }
            }
        }
    }

    // Section 6: Y = 96..111 -> Sumo Combat Ring at Y=100 (Radius 8)
    if y_section == 6 {
        for lx in 0..16 {
            for lz in 0..16 {
                let wx = chunk_x * 16 + lx;
                let wz = chunk_z * 16 + lz;
                let dist_sq = wx * wx + wz * wz;
                if dist_sq <= 64 {
                    let b = if dist_sq >= 49 {
                        BLOCK_RED_CONCRETE // Danger zone ring!
                    } else if dist_sq <= 4 {
                        BLOCK_SEA_LANTERN // Center ring
                    } else if (wx + wz).rem_euclid(2) == 0 {
                        BLOCK_GOLD
                    } else {
                        BLOCK_YELLOW_CONCRETE
                    };
                    blocks[subchunk_idx(lx, 100 - y_base, lz)] = b;
                    modified = true;
                }
            }
        }
    }

    if modified { Some(blocks) } else { None }
}

/// Generates a world chunk for any specified `GameWorld` (`CLevelChunk`, Packet ID 58).
pub fn encode_world_chunk(world: GameWorld, chunk_x: i32, chunk_z: i32) -> (u16, Vec<u8>) {
    let mut writer = Vec::new();
    let dimension = world.bedrock_dimension_id();
    let sub_chunk_count = 24u32; // -4..20

    write_var_int(&mut writer, chunk_x);
    write_var_int(&mut writer, chunk_z);
    write_var_int(&mut writer, dimension);
    write_var_uint(&mut writer, sub_chunk_count);
    writer.push(0); // sub-chunk request limit: false
    writer.push(0); // cache_enabled: false
    write_var_uint(&mut writer, 0); // blob count = 0

    let mut chunk_data = Vec::new();

    for i in 0..24 {
        let y_section = (i as i8) - 4;
        chunk_data.extend_from_slice(&[SUBCHUNK_VERSION, 1, y_section as u8]);

        let subchunk_opt = match world {
            GameWorld::Hub => {
                if y_section == 3 {
                    // Y = 48..63: solid stone foundation below the Hub lobby
                    write_single_block_storage(&mut chunk_data, BLOCK_STONE);
                    continue;
                }
                build_grand_hub_subchunk(chunk_x, chunk_z, y_section)
            }
            GameWorld::TntRun => build_tntrun_world_subchunk(chunk_x, chunk_z, y_section),
            GameWorld::Spleef => build_spleef_world_subchunk(chunk_x, chunk_z, y_section),
            GameWorld::Sumo => build_sumo_world_subchunk(chunk_x, chunk_z, y_section),
        };

        if let Some(blocks) = subchunk_opt {
            write_subchunk_from_blocks(&mut chunk_data, &blocks);
        } else {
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

/// Generates a Zelria Grand Hub & Sky Arena chunk (`CLevelChunk`, Packet ID 58) at `(chunk_x, chunk_z)`.
pub fn encode_lobby_chunk(chunk_x: i32, chunk_z: i32) -> (u16, Vec<u8>) {
    encode_world_chunk(GameWorld::Hub, chunk_x, chunk_z)
}
