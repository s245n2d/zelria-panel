use std::io::{Cursor, Read};
use base64::{engine::general_purpose, Engine as _};
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use crate::protocol::{
    read_string, read_var_int, read_var_uint, write_block_pos, write_string, write_var_int,
    write_var_long, write_var_uint, write_var_ulong, write_vec3,
};

pub static BIOME_DEFINITIONS: &[u8] = include_bytes!("../../assets/biome_definitions.bin");
pub static ITEM_REGISTRY_PAYLOAD: &[u8] = include_bytes!("../../assets/item_registry.bin");

// Packet IDs
pub const ID_LOGIN: u16 = 1;
pub const ID_PLAY_STATUS: u16 = 2;
pub const ID_DISCONNECT: u16 = 5;
pub const ID_RESOURCE_PACKS_INFO: u16 = 6;
pub const ID_RESOURCE_PACK_STACK: u16 = 7;
pub const ID_RESOURCE_PACK_CLIENT_RESPONSE: u16 = 8;
pub const ID_TEXT: u16 = 9;
pub const ID_START_GAME: u16 = 11;
pub const ID_UPDATE_ATTRIBUTES: u16 = 29;
pub const ID_SET_ACTOR_DATA: u16 = 39;
pub const ID_CRAFTING_DATA: u16 = 52;
pub const ID_LEVEL_CHUNK: u16 = 58;
pub const ID_REQUEST_CHUNK_RADIUS: u16 = 69;
pub const ID_CHUNK_RADIUS_UPDATED: u16 = 70;
pub const ID_SET_TITLE: u16 = 88;
pub const ID_SET_LOCAL_PLAYER_AS_INITIALIZED: u16 = 113;
pub const ID_NETWORK_CHUNK_PUBLISHER_UPDATE: u16 = 121;
pub const ID_BIOME_DEFINITION_LIST: u16 = 122;
pub const ID_NETWORK_SETTINGS: u16 = 143;
pub const ID_PLAYER_AUTH_INPUT: u16 = 144;
pub const ID_CREATIVE_CONTENT: u16 = 145;
pub const ID_ITEM_REGISTRY: u16 = 162;
pub const ID_UPDATE_ABILITIES: u16 = 187;
pub const ID_REQUEST_NETWORK_SETTINGS: u16 = 193;
pub const ID_JIGSAW_STRUCTURE_DATA: u16 = 313;
pub const ID_VOXEL_SHAPES: u16 = 337;

pub const PLAY_STATUS_LOGIN_SUCCESS: i32 = 0;
pub const PLAY_STATUS_PLAYER_SPAWN: i32 = 3;

// --- Serverbound Packet Parsers ---

pub fn parse_request_network_settings(payload: &[u8]) -> Option<i32> {
    if payload.len() < 4 {
        return None;
    }
    Some(i32::from_be_bytes([
        payload[0], payload[1], payload[2], payload[3],
    ]))
}

#[derive(Debug, Clone)]
pub struct LoginPlayerInfo {
    pub protocol_version: i32,
    pub display_name: String,
    pub xuid: String,
    pub uuid: Uuid,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct AuthPayload {
    #[serde(default)]
    token: String,
}

pub fn parse_login(payload: &[u8]) -> Result<LoginPlayerInfo, String> {
    let mut cursor = Cursor::new(payload);
    let mut proto_bytes = [0u8; 4];
    cursor
        .read_exact(&mut proto_bytes)
        .map_err(|e| e.to_string())?;
    let protocol_version = i32::from_be_bytes(proto_bytes);

    let _conn_req_len =
        read_var_uint(&mut cursor).ok_or_else(|| "Failed to read connection_request_len".to_string())?;

    let mut jwt_len_bytes = [0u8; 4];
    cursor
        .read_exact(&mut jwt_len_bytes)
        .map_err(|e| e.to_string())?;
    let jwt_len = u32::from_le_bytes(jwt_len_bytes) as usize;
    if jwt_len > payload.len() {
        return Err("Invalid jwt_len".into());
    }
    let mut jwt_buf = vec![0u8; jwt_len];
    cursor.read_exact(&mut jwt_buf).map_err(|e| e.to_string())?;

    let mut raw_token_len_bytes = [0u8; 4];
    cursor
        .read_exact(&mut raw_token_len_bytes)
        .map_err(|e| e.to_string())?;
    let raw_token_len = u32::from_le_bytes(raw_token_len_bytes) as usize;
    if raw_token_len > payload.len() {
        return Err("Invalid raw_token_len".into());
    }
    let mut raw_token_buf = vec![0u8; raw_token_len];
    cursor
        .read_exact(&mut raw_token_buf)
        .map_err(|e| e.to_string())?;

    let mut display_name = String::from("ZelriaPlayer");
    let mut xuid = String::new();
    let mut uuid = Uuid::new_v4();

    if let Ok(auth) = serde_json::from_slice::<AuthPayload>(&jwt_buf)
        && !auth.token.is_empty()
        && let Some(claims_b64) = auth.token.split('.').nth(1)
        && let Ok(claims_bytes) = general_purpose::URL_SAFE_NO_PAD
            .decode(claims_b64)
            .or_else(|_| general_purpose::STANDARD.decode(claims_b64))
        && let Ok(val) = serde_json::from_slice::<Value>(&claims_bytes)
    {
        if let Some(name) = val.get("xname").and_then(Value::as_str)
            && !name.is_empty()
        {
            display_name = name.to_string();
        }
        if let Some(xid) = val.get("xid").and_then(Value::as_str) {
            xuid = xid.to_string();
        }
        if let Some(leguuid) = val.get("leguuid").and_then(Value::as_str)
            && let Ok(u) = Uuid::parse_str(leguuid)
        {
            uuid = u;
        }
    }

    // Fallback: check raw_token (ClientData) for ThirdPartyName
    if display_name == "ZelriaPlayer"
        && let Ok(raw_str) = std::str::from_utf8(&raw_token_buf)
        && let Some(claims_b64) = raw_str.split('.').nth(1)
        && let Ok(claims_bytes) = general_purpose::URL_SAFE_NO_PAD
            .decode(claims_b64)
            .or_else(|_| general_purpose::STANDARD.decode(claims_b64))
        && let Ok(val) = serde_json::from_slice::<Value>(&claims_bytes)
        && let Some(tp_name) = val.get("ThirdPartyName").and_then(Value::as_str)
        && !tp_name.is_empty()
    {
        display_name = tp_name.to_string();
    }

    Ok(LoginPlayerInfo {
        protocol_version,
        display_name,
        xuid,
        uuid,
    })
}

pub fn parse_resource_pack_response(payload: &[u8]) -> Option<u8> {
    let mut cursor = Cursor::new(payload);
    let encoded_status = read_var_uint(&mut cursor)?;
    let response = u8::try_from(encoded_status.checked_add(1)?).ok()?;
    let _status_name = read_string(&mut cursor)?;
    Some(response)
}

pub fn parse_request_chunk_radius(payload: &[u8]) -> Option<i32> {
    let mut cursor = Cursor::new(payload);
    read_var_int(&mut cursor)
}

pub fn parse_text(payload: &[u8]) -> Option<String> {
    let mut cursor = Cursor::new(payload);
    let mut header = [0u8; 3];
    cursor.read_exact(&mut header).ok()?;
    let text_type = header[2];
    match text_type {
        1 | 7 | 8 => {
            // Chat / Whisper / Announcement: source_name + message
            let _source = read_string(&mut cursor)?;
            read_string(&mut cursor)
        }
        _ => read_string(&mut cursor),
    }
}

// --- Clientbound Packet Builders ---

pub fn encode_network_settings(compression_threshold: u16) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(11);
    buf.extend_from_slice(&compression_threshold.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes()); // 0 = Zlib/Deflate
    buf.push(0); // client_throttle_enabled = false
    buf.push(0); // client_throttle_threshold = 0
    buf.extend_from_slice(&0.0f32.to_le_bytes()); // client_throttle_scalar = 0.0
    (ID_NETWORK_SETTINGS, buf)
}

pub fn encode_play_status(status: i32) -> (u16, Vec<u8>) {
    (ID_PLAY_STATUS, status.to_be_bytes().to_vec())
}

pub fn encode_resource_packs_info() -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(32);
    buf.push(0); // resource_pack_required: false
    buf.push(0); // has_addon_packs: false
    buf.push(0); // has_scripts: false
    buf.push(0); // force_disable_vibrant_visuals: false
    // world_template_id_and_version: PackIdVersion (Uuid::nil() 16 bytes + empty String)
    buf.extend_from_slice(Uuid::nil().as_bytes());
    write_string(&mut buf, "");
    // resource_packs: Vec<PackInfoData> length = 0 (VarUInt)
    write_var_uint(&mut buf, 0);
    (ID_RESOURCE_PACKS_INFO, buf)
}

pub fn encode_resource_pack_stack(base_game_version: &str) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(32);
    buf.push(0); // texture_pack_required: false
    write_var_uint(&mut buf, 0); // texture_pack_list: Vec<PackInstanceId> len = 0
    write_string(&mut buf, base_game_version);
    // experiments: toggles len = 0 (u32 LE) + experiments_ever_toggled (bool = false)
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.push(0);
    buf.push(0); // include_editor_packs: false
    (ID_RESOURCE_PACK_STACK, buf)
}

pub fn encode_jigsaw_structure_data() -> (u16, Vec<u8>) {
    // Bedrock NBT Compound with 4 empty lists: processors, template_pools, jigsaws, structure_sets
    let mut buf = Vec::with_capacity(96);
    buf.push(10); // COMPOUND_ID
    write_string(&mut buf, ""); // root name = ""
    for name in ["processors", "template_pools", "jigsaws", "structure_sets"] {
        buf.push(9); // LIST_ID
        write_string(&mut buf, name);
        buf.push(0); // list element type = END_ID (0)
        write_var_int(&mut buf, 0); // list length = 0 (ZigZag VarInt)
    }
    buf.push(0); // END_ID
    (ID_JIGSAW_STRUCTURE_DATA, buf)
}

pub fn encode_voxel_shapes() -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(4);
    write_var_uint(&mut buf, 0);
    write_var_uint(&mut buf, 0);
    buf.extend_from_slice(&0u16.to_le_bytes());
    (ID_VOXEL_SHAPES, buf)
}

pub fn encode_start_game(
    runtime_id: u64,
    spawn_x: f32,
    spawn_y: f32,
    spawn_z: f32,
    mc_version: &str,
    level_name: &str,
) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(256);

    // entity_id (VarLong) & runtime_entity_id (VarULong)
    write_var_long(&mut buf, runtime_id as i64);
    write_var_ulong(&mut buf, runtime_id);
    // player_gamemode: GameType (VarInt: 2 = Adventure, 1 = Creative, 0 = Survival)
    write_var_int(&mut buf, 2);
    // position (Vector3<f32> - eye height position)
    write_vec3(&mut buf, spawn_x, spawn_y + 1.62, spawn_z);
    // pitch (f32), yaw (f32)
    buf.extend_from_slice(&0.0f32.to_le_bytes());
    buf.extend_from_slice(&0.0f32.to_le_bytes());

    // --- LevelSettings ---
    buf.extend_from_slice(&0u64.to_le_bytes()); // seed: u64
    buf.extend_from_slice(&0i16.to_le_bytes()); // spawn_biome_type: i16
    write_string(&mut buf, ""); // custom_biome_name
    write_var_int(&mut buf, 0); // dimension: 0 (Overworld)
    write_var_int(&mut buf, 1); // generator_type: 1 (Infinite)
    write_var_int(&mut buf, 2); // world_gamemode: 2 (Adventure)
    buf.push(0); // hardcore: false
    write_var_int(&mut buf, 1); // difficulty: 1 (Easy)
    write_block_pos(&mut buf, 0, 65, 0); // spawn_position: BlockPos
    buf.push(1); // has_achievements_disabled: true
    write_var_int(&mut buf, 0); // editor_world_type: 0
    buf.push(0); // is_created_in_editor: false
    buf.push(0); // is_exported_from_editor: false
    buf.push(0); // editor_level_migration_version: u8 = 0
    write_var_int(&mut buf, 6000); // day_cycle_stop_time: 6000 (noon)
    write_var_uint(&mut buf, 0); // education_edition_offer: 0
    buf.push(0); // has_education_features_enabled: false
    write_string(&mut buf, ""); // education_product_id
    buf.extend_from_slice(&0.0f32.to_le_bytes()); // rain_level: 0.0
    buf.extend_from_slice(&0.0f32.to_le_bytes()); // lightning_level: 0.0
    buf.push(0); // has_confirmed_platform_locked_content: false
    buf.push(1); // was_multiplayer_intended: true
    buf.push(1); // was_lan_broadcasting_intended: true
    write_var_int(&mut buf, 4); // xbox_live_broadcast_setting: Public (4)
    write_var_int(&mut buf, 4); // platform_broadcast_setting: Public (4)
    buf.push(1); // commands_enabled: true
    buf.push(0); // is_texture_packs_required: false
    write_var_uint(&mut buf, 0); // rule_data: Vec<GameRule> len = 0
    // experiments: toggles len = 0 (u32 LE) + experiments_ever_toggled (false)
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.push(0);
    buf.push(0); // bonus_chest: false
    buf.push(0); // has_start_with_map_enabled: false
    buf.push(2); // permission_level: u8 = 2
    buf.extend_from_slice(&4i32.to_le_bytes()); // server_simulation_distance: i32 = 4
    buf.push(0); // has_locked_behavior_pack: false
    buf.push(0); // has_locked_resource_pack: false
    buf.push(0); // is_from_locked_world_template: false
    buf.push(0); // is_using_msa_gamertags_only: false
    buf.push(0); // is_from_world_template: false
    buf.push(0); // is_world_template_option_locked: false
    buf.push(0); // is_only_spawning_v1_villagers: false
    buf.push(0); // is_disabling_personas: false
    buf.push(0); // is_disabling_custom_skins: false
    buf.push(0); // emote_chat_muted: false
    write_string(&mut buf, mc_version); // game_version
    buf.extend_from_slice(&0i32.to_le_bytes()); // limited_world_width: 0
    buf.extend_from_slice(&0i32.to_le_bytes()); // limited_world_height: 0
    buf.push(1); // new_nether: true
    write_string(&mut buf, ""); // edu_shared_uri_button_name
    write_string(&mut buf, ""); // edu_shared_uri_link_uri
    buf.push(0); // override_force_experimental_gameplay_has_value: false
    buf.push(0); // chat_restriction_level: i8 = 0
    buf.push(0); // disable_player_interactions: false
    write_var_int(&mut buf, 0); // server_editor_connection_policy: VarInt(0)
    buf.push(0); // allow_anonymous_block_drops_in_editor_worlds: false

    // --- Post-LevelSettings fields ---
    write_string(&mut buf, ""); // level_id
    write_string(&mut buf, level_name); // level_name
    write_string(&mut buf, ""); // premium_world_template_id
    buf.push(0); // is_trial: false
    write_var_int(&mut buf, 0); // rewind_history_size: VarInt(0)
    buf.push(1); // server_authoritative_block_breaking: true
    buf.extend_from_slice(&6000u64.to_le_bytes()); // current_level_time: u64
    write_var_int(&mut buf, 0); // enchantment_seed: VarInt(0)
    write_var_uint(&mut buf, 0); // block_properties: Vec<BlockProperty> len = 0
    write_string(&mut buf, &Uuid::default().to_string()); // multiplayer_correlation_id
    buf.push(1); // enable_itemstack_net_manager: true
    write_string(&mut buf, "ZelriaEngine"); // server_version
    // player_property_data: empty NbtCompound (compound_id: 10, compound_len: VarUInt(0), compound_end: 0)
    buf.push(10);
    write_var_uint(&mut buf, 0);
    buf.push(0);
    buf.extend_from_slice(&0u64.to_le_bytes()); // block_registry_checksum: u64 = 0
    buf.extend_from_slice(Uuid::nil().as_bytes()); // world_template_id: Uuid
    buf.push(0); // enable_clientside_generation: false
    buf.push(1); // blocknetwork_ids_are_hashed: true
    buf.push(1); // server_auth_sounds: true
    buf.push(0); // server_join_information: Option<ServerJoinInformation> = None
    // telemetry: ServerTelemetryData (4 empty strings)
    write_string(&mut buf, "");
    write_string(&mut buf, "");
    write_string(&mut buf, "");
    write_string(&mut buf, "");

    (ID_START_GAME, buf)
}

pub fn encode_biome_definition_list() -> (u16, Vec<u8>) {
    (ID_BIOME_DEFINITION_LIST, BIOME_DEFINITIONS.to_vec())
}

pub fn encode_item_registry() -> (u16, Vec<u8>) {
    (ID_ITEM_REGISTRY, ITEM_REGISTRY_PAYLOAD.to_vec())
}

pub fn encode_creative_content() -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(4);
    write_var_uint(&mut buf, 0); // groups: 0
    write_var_uint(&mut buf, 0); // entries: 0
    (ID_CREATIVE_CONTENT, buf)
}

pub fn encode_crafting_data() -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(16);
    for _ in 0..11 {
        write_var_uint(&mut buf, 0);
    }
    buf.push(0); // clean_recipes: false
    (ID_CRAFTING_DATA, buf)
}

pub fn encode_set_actor_data(runtime_id: u64) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(64);
    write_var_ulong(&mut buf, runtime_id);

    // 5 metadata entries: FLAGS(0), FLAGS_TWO(92), SCALE(38), WIDTH(53), HEIGHT(54)
    write_var_uint(&mut buf, 5);

    // 1. FLAGS (key = 0, type = 7 Int64): HAS_GRAVITY(48) | CLIMB(19) | HAS_COLLISION(47) | BREATHING(35)
    let flags: i64 = (1i64 << 48) | (1i64 << 19) | (1i64 << 47) | (1i64 << 35);
    write_var_uint(&mut buf, 0);
    write_var_uint(&mut buf, 7);
    buf.push(7);
    write_var_long(&mut buf, flags);

    // 2. FLAGS_TWO (key = 92, type = 7 Int64): 0
    write_var_uint(&mut buf, 92);
    write_var_uint(&mut buf, 7);
    buf.push(7);
    write_var_long(&mut buf, 0);

    // 3. SCALE (key = 38, type = 3 Float): 1.0
    write_var_uint(&mut buf, 38);
    write_var_uint(&mut buf, 3);
    buf.push(3);
    buf.extend_from_slice(&1.0f32.to_le_bytes());

    // 4. WIDTH (key = 53, type = 3 Float): 0.6
    write_var_uint(&mut buf, 53);
    write_var_uint(&mut buf, 3);
    buf.push(3);
    buf.extend_from_slice(&0.6f32.to_le_bytes());

    // 5. HEIGHT (key = 54, type = 3 Float): 1.8
    write_var_uint(&mut buf, 54);
    write_var_uint(&mut buf, 3);
    buf.push(3);
    buf.extend_from_slice(&1.8f32.to_le_bytes());

    // synced_properties: int_entries_list = 0, float_entries_list = 0
    write_var_uint(&mut buf, 0);
    write_var_uint(&mut buf, 0);

    // tick: VarULong(0)
    write_var_ulong(&mut buf, 0);
    (ID_SET_ACTOR_DATA, buf)
}

pub fn encode_update_abilities(runtime_id: u64) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(48);
    buf.extend_from_slice(&(runtime_id as i64).to_le_bytes()); // target_player_raw_id: i64
    buf.push(1); // player_permissions: Member (1)
    buf.push(0); // command_permissions: Any (0)
    write_var_uint(&mut buf, 1); // layers: Vec len = 1
    // Layer 0 (LAYER_BASE):
    buf.extend_from_slice(&0u16.to_le_bytes()); // serialized_layer: 0
    let abilities_set: u32 = (1 << 20) - 1;
    // Enable DoorsAndSwitches(2), OpenContainers(3), AttackPlayers(4), AttackMobs(5), Invulnerable(8), WalkSpeed(15)
    let ability_value: u32 = (1 << 2) | (1 << 3) | (1 << 4) | (1 << 5) | (1 << 8) | (1 << 15);
    buf.extend_from_slice(&abilities_set.to_le_bytes());
    buf.extend_from_slice(&ability_value.to_le_bytes());
    buf.extend_from_slice(&0.05f32.to_le_bytes()); // fly_speed
    buf.extend_from_slice(&1.0f32.to_le_bytes()); // vertical_fly_speed
    buf.extend_from_slice(&0.1f32.to_le_bytes()); // walk_speed
    (ID_UPDATE_ABILITIES, buf)
}

pub fn encode_update_attributes(runtime_id: u64) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(256);
    write_var_ulong(&mut buf, runtime_id);

    let attrs = [
        ("minecraft:movement", 0.0f32, 3.402_823_5e38f32, 0.1f32),
        ("minecraft:underwater_movement", 0.0, 3.402_823_5e38, 0.02),
        ("minecraft:gravity", 0.0, 1.0, 0.08),
        ("minecraft:air", 0.0, 400.0, 400.0),
        ("minecraft:health", 0.0, 20.0, 20.0),
        ("minecraft:player.hunger", 0.0, 20.0, 20.0),
    ];

    write_var_uint(&mut buf, attrs.len() as u32);
    for (name, min_v, max_v, cur_v) in attrs {
        buf.extend_from_slice(&min_v.to_le_bytes());
        buf.extend_from_slice(&max_v.to_le_bytes());
        buf.extend_from_slice(&cur_v.to_le_bytes());
        buf.extend_from_slice(&min_v.to_le_bytes()); // default_min
        buf.extend_from_slice(&max_v.to_le_bytes()); // default_max
        buf.extend_from_slice(&cur_v.to_le_bytes()); // default_val
        write_string(&mut buf, name);
        write_var_uint(&mut buf, 0); // modifiers: len = 0
    }

    write_var_ulong(&mut buf, 0); // tick
    (ID_UPDATE_ATTRIBUTES, buf)
}

pub fn encode_chunk_radius_updated(radius: i32) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(8);
    write_var_int(&mut buf, radius);
    (ID_CHUNK_RADIUS_UPDATED, buf)
}

pub fn encode_network_chunk_publisher_update(
    x: i32,
    y: i32,
    z: i32,
    radius_blocks: u32,
) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(24);
    write_block_pos(&mut buf, x, y, z);
    write_var_uint(&mut buf, radius_blocks);
    buf.extend_from_slice(&0u32.to_le_bytes()); // server_build_chunk_list len = 0 (u32 LE)
    (ID_NETWORK_CHUNK_PUBLISHER_UPDATE, buf)
}

pub fn encode_system_message(message: &str) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(32 + message.len());
    buf.push(0); // needs_translation: false
    buf.push(0); // category: 0 (Raw/System/Tip)
    buf.push(6); // TextPacketType::System = 6
    write_string(&mut buf, message);
    write_string(&mut buf, ""); // xuid
    write_string(&mut buf, ""); // platform_chat_id
    buf.push(0); // filtered_message: None
    (ID_TEXT, buf)
}
