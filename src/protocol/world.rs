use crate::protocol::{write_var_int, write_var_uint};

// Exact Bedrock 1.26.60 Block Network IDs (from block_states.nbt)
pub const BLOCK_AIR: u32 = 3_690_217_760;          // minecraft:air
pub const BLOCK_STONE: u32 = 2_150_698_529;        // minecraft:stone
pub const BLOCK_GRASS: u32 = 3_727_763_636;        // minecraft:grass_block
pub const BLOCK_BEDROCK: u32 = 4_121_722_107;      // minecraft:bedrock
pub const BLOCK_QUARTZ: u32 = 1_808_046_669;       // minecraft:quartz_block (pillar_axis=y)
pub const BLOCK_SEA_LANTERN: u32 = 3_369_464_788;  // minecraft:sea_lantern
pub const BLOCK_GOLD: u32 = 1_549_804_739;         // minecraft:gold_block

const SUBCHUNK_VERSION: u8 = 9;

/// Writes a single-value (0 bits per entry) block storage palette
fn write_single_block_storage(buf: &mut Vec<u8>, block_network_id: u32) {
    // bits_per_entry = 0 => (0 << 1) | 1 = 1
    buf.push(1);
    write_var_int(buf, block_network_id as i32);
}

/// Writes an indirect (bits_per_entry > 0) 16x16x16 block storage
fn write_indirect_block_storage(
    buf: &mut Vec<u8>,
    bits_per_entry: u8,
    indices: &[u8; 4096],
    palette: &[u32],
) {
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
    for &block_id in palette {
        write_var_int(buf, block_id as i32);
    }
}

/// Generates a Zelria Hub lobby chunk (`CLevelChunk`, Packet ID 58) at `(chunk_x, chunk_z)`.
/// - Subchunks range from `y_section = -4` (`Y = -64`) to `y_section = 19` (`Y = 304`), total 24 subchunks.
/// - Subchunk `y_section = 4` (`Y = 64..79`) has the Zelria Hub floor at `Y = 64` (local `y = 0`):
///   - Within radius 3 chunks of `(0, 0)`: ornate quartz/gold/sea_lantern hub plaza!
///   - Outside: grass_block / stone floor so players never fall into the void.
pub fn encode_lobby_chunk(chunk_x: i32, chunk_z: i32) -> (u16, Vec<u8>) {
    let mut writer = Vec::new();
    let dimension = 0i32; // Overworld
    let sub_chunk_count = 24u32; // -4..20

    write_var_int(&mut writer, chunk_x);
    write_var_int(&mut writer, chunk_z);
    write_var_int(&mut writer, dimension);
    write_var_uint(&mut writer, sub_chunk_count);
    writer.push(0); // sub-chunk request limit: false
    writer.push(0); // cache_enabled: false

    // Blob count = 0 when cache_enabled is false
    write_var_uint(&mut writer, 0);

    let mut chunk_data = Vec::new();

    for i in 0..24 {
        let y_section = (i as i8) - 4;
        chunk_data.extend_from_slice(&[SUBCHUNK_VERSION, 1, y_section as u8]);

        if y_section == 3 {
            // Y = 48..63: solid stone foundation below the lobby
            write_single_block_storage(&mut chunk_data, BLOCK_STONE);
        } else if y_section == 4 {
            // Y = 64..79: local y=0 is Y=64 floor, local y=1..15 is air
            // Bedrock subchunk indexing order: (x * 16 + z) * 16 + y
            let mut indices = [0u8; 4096];
            let palette = [
                BLOCK_AIR,         // 0
                BLOCK_QUARTZ,      // 1
                BLOCK_SEA_LANTERN, // 2
                BLOCK_GOLD,        // 3
                BLOCK_GRASS,       // 4
            ];

            for lx in 0..16i32 {
                for lz in 0..16i32 {
                    let wx = chunk_x * 16 + lx;
                    let wz = chunk_z * 16 + lz;
                    let dist_sq = wx * wx + wz * wz;

                    // Floor block at local y = 0 (world Y = 64)
                    let floor_idx = if dist_sq <= 9 {
                        // Spawn center circle: Gold & Sea Lantern
                        if dist_sq <= 2 { 2 } else { 3 }
                    } else if wx.abs() <= 32 && wz.abs() <= 32 {
                        // Hub plaza: Quartz with Sea Lantern grid lines
                        if wx % 8 == 0 || wz % 8 == 0 {
                            2
                        } else {
                            1
                        }
                    } else {
                        4 // Grass outside plaza
                    };

                    let idx_y0 = ((lx as usize) * 16 + (lz as usize)) * 16;
                    indices[idx_y0] = floor_idx;
                }
            }

            // 5 palette entries -> bits_per_entry = 4
            write_indirect_block_storage(&mut chunk_data, 4, &indices, &palette);
        } else {
            // Air subchunk
            write_single_block_storage(&mut chunk_data, BLOCK_AIR);
        }
    }

    // 24 Biome sections (each single-value palette: biome 1 = plains)
    for _ in 0..24 {
        chunk_data.push(1); // (0 << 1) | 1
        write_var_int(&mut chunk_data, 1); // Plains biome ID = 1
    }

    // Border block count = 0
    chunk_data.push(0);

    // Write raw chunk_data length + bytes
    write_var_uint(&mut writer, chunk_data.len() as u32);
    writer.extend_from_slice(&chunk_data);

    // client_biome_update: false
    writer.push(0);

    (58, writer)
}
