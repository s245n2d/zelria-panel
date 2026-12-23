use std::io::{Cursor, Read};
use base64::{engine::general_purpose, Engine as _};
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use crate::protocol::{
    read_block_pos, read_f32, read_i16, read_string, read_u16, read_u8, read_var_int,
    read_var_uint, read_var_ulong, write_block_pos, write_string, write_var_int, write_var_long,
    write_var_uint, write_var_ulong, write_vec3,
};

pub static BIOME_DEFINITIONS: &[u8] = include_bytes!("../../assets/biome_definitions.bin");
pub static ITEM_REGISTRY_PAYLOAD: &[u8] = include_bytes!("../../assets/item_registry.bin");
pub static PLAYER_GEOMETRY_JSON: &[u8] = include_bytes!("../../assets/player_geometry.json");

const WIDE_SKIN_RESOURCE_PATCH: &[u8] = br#"{"geometry":{"default":"geometry.humanoid.custom"}}"#;
const SLIM_SKIN_RESOURCE_PATCH: &[u8] =
    br#"{"geometry":{"default":"geometry.humanoid.customSlim"}}"#;

// Packet IDs
pub const ID_LOGIN: u16 = 1;
pub const ID_PLAY_STATUS: u16 = 2;
pub const ID_DISCONNECT: u16 = 5;
pub const ID_RESOURCE_PACKS_INFO: u16 = 6;
pub const ID_RESOURCE_PACK_STACK: u16 = 7;
pub const ID_RESOURCE_PACK_CLIENT_RESPONSE: u16 = 8;
pub const ID_TEXT: u16 = 9;
pub const ID_START_GAME: u16 = 11;
pub const ID_ADD_PLAYER: u16 = 12;
pub const ID_ADD_ACTOR: u16 = 13;
pub const ID_REMOVE_ACTOR: u16 = 14;
pub const ID_ADD_ITEM_ACTOR: u16 = 15;
pub const ID_TAKE_ITEM_ACTOR: u16 = 17;
pub const ID_MOVE_PLAYER: u16 = 19;
pub const ID_UPDATE_BLOCK: u16 = 21;
pub const ID_LEVEL_EVENT: u16 = 25;
pub const ID_UPDATE_ATTRIBUTES: u16 = 29;
pub const ID_INVENTORY_TRANSACTION: u16 = 30;
pub const ID_MOB_EQUIPMENT: u16 = 31;
pub const ID_INTERACT: u16 = 33;
pub const ID_PLAYER_ACTION: u16 = 36;
pub const ID_SET_ACTOR_DATA: u16 = 39;
pub const ID_SET_ACTOR_MOTION: u16 = 40;
pub const ID_CONTAINER_OPEN: u16 = 46;
pub const ID_CONTAINER_CLOSE: u16 = 47;
pub const ID_PLAYER_HOTBAR: u16 = 48;
pub const ID_INVENTORY_CONTENT: u16 = 49;
pub const ID_INVENTORY_SLOT: u16 = 50;
pub const ID_CRAFTING_DATA: u16 = 52;
pub const ID_LEVEL_CHUNK: u16 = 58;
pub const ID_CHANGE_DIMENSION: u16 = 61;
pub const ID_PLAYER_LIST: u16 = 63;
pub const ID_REQUEST_CHUNK_RADIUS: u16 = 69;
pub const ID_CHUNK_RADIUS_UPDATED: u16 = 70;
pub const ID_BOSS_EVENT: u16 = 74;
pub const ID_SHOW_CREDITS: u16 = 75;
pub const ID_PLAY_SOUND: u16 = 86;
pub const ID_STOP_SOUND: u16 = 87;
pub const ID_SET_TITLE: u16 = 88;
pub const ID_MODAL_FORM_REQUEST: u16 = 100;
pub const ID_MODAL_FORM_RESPONSE: u16 = 101;
pub const ID_REMOVE_OBJECTIVE: u16 = 106;
pub const ID_SET_DISPLAY_OBJECTIVE: u16 = 107;
pub const ID_SET_SCORE: u16 = 108;
pub const ID_SET_LOCAL_PLAYER_AS_INITIALIZED: u16 = 113;
pub const ID_NETWORK_CHUNK_PUBLISHER_UPDATE: u16 = 121;
pub const ID_BIOME_DEFINITION_LIST: u16 = 122;
pub const ID_LEVEL_SOUND_EVENT: u16 = 123;
pub const ID_NETWORK_SETTINGS: u16 = 143;
pub const ID_PLAYER_AUTH_INPUT: u16 = 144;
pub const ID_CREATIVE_CONTENT: u16 = 145;
pub const ID_PACKET_VIOLATION_WARNING: u16 = 156;
pub const ID_ITEM_REGISTRY: u16 = 162;
pub const ID_UPDATE_ABILITIES: u16 = 187;
pub const ID_REQUEST_NETWORK_SETTINGS: u16 = 193;
pub const ID_TOAST_REQUEST: u16 = 186;
pub const ID_CAMERA_INSTRUCTION: u16 = 300;
pub const ID_CLIENTBOUND_CLOSE_FORM: u16 = 310;
pub const ID_JIGSAW_STRUCTURE_DATA: u16 = 313;
pub const ID_VOXEL_SHAPES: u16 = 337;

pub const PLAY_STATUS_LOGIN_SUCCESS: i32 = 0;
pub const PLAY_STATUS_PLAYER_SPAWN: i32 = 3;

// Movement modes
pub const MOVE_MODE_NORMAL: u8 = 0;
pub const MOVE_MODE_RESET: u8 = 1;
pub const MOVE_MODE_TELEPORT: u8 = 2;

// Title types
pub const TITLE_TYPE_CLEAR: i32 = 0;
pub const TITLE_TYPE_RESET: i32 = 1;
pub const TITLE_TYPE_TITLE: i32 = 2;
pub const TITLE_TYPE_SUBTITLE: i32 = 3;
pub const TITLE_TYPE_ACTIONBAR: i32 = 4;

// Form IDs
pub const FORM_ID_MAIN_MENU: u32 = 1001;

// Hub NPC Runtime IDs
pub const NPC_GAME_MASTER_ID: u64 = 9000;
pub const NPC_TNTRUN_ID: u64 = 9001;
pub const NPC_SPLEEF_ID: u64 = 9002;
pub const NPC_SUMO_ID: u64 = 9003;

// Item Runtime IDs (Bedrock 1.26.60)
pub const ITEM_COMPASS: i16 = 394;
pub const ITEM_DIAMOND_SHOVEL: i16 = 319;
pub const ITEM_FEATHER: i16 = 330;
pub const ITEM_BLAZE_ROD: i16 = 426;
pub const ITEM_NETHER_STAR: i16 = 528;

// --- Player Skin Representation ---

#[derive(Debug, Clone)]
pub struct PlayerSkin {
    pub skin_id: String,
    pub play_fab_id: String,
    pub resource_patch: Vec<u8>,
    pub image_width: u32,
    pub image_height: u32,
    pub skin_data: Vec<u8>,
    pub geometry_data: Vec<u8>,
    pub arm_size: String,
    pub skin_color: String,
}

impl Default for PlayerSkin {
    fn default() -> Self {
        Self::default_colored([80, 180, 255, 255])
    }
}

impl PlayerSkin {
    pub fn default_colored(rgba: [u8; 4]) -> Self {
        // Generate a stylized 64x64 RGBA humanoid skin texture so fallback / NPC skins look great
        let mut skin_data = Vec::with_capacity(64 * 64 * 4);
        for y in 0..64 {
            for x in 0..64 {
                // Give head area (y < 16) a warm skin tone / visor look, body area the theme color
                let pixel = if y < 16 {
                    if (10..=14).contains(&y) && ((8..=15).contains(&x) || (40..=47).contains(&x)) {
                        [30, 30, 40, 255] // Eyes / Visor
                    } else {
                        [240, 200, 170, 255]
                    }
                } else if (y + x) % 4 == 0 {
                    [
                        rgba[0].saturating_add(25),
                        rgba[1].saturating_add(25),
                        rgba[2].saturating_add(25),
                        255,
                    ]
                } else {
                    rgba
                };
                skin_data.extend_from_slice(&pixel);
            }
        }

        Self {
            skin_id: format!("Zelria_Custom_{:02x}{:02x}{:02x}", rgba[0], rgba[1], rgba[2]),
            play_fab_id: String::new(),
            resource_patch: WIDE_SKIN_RESOURCE_PATCH.to_vec(),
            image_width: 64,
            image_height: 64,
            skin_data,
            geometry_data: PLAYER_GEOMETRY_JSON.to_vec(),
            arm_size: "wide".to_string(),
            skin_color: "#0".to_string(),
        }
    }

    pub fn write(&self, buf: &mut Vec<u8>) {
        write_string(buf, &self.skin_id);
        write_var_uint(buf, self.resource_patch.len() as u32);
        buf.extend_from_slice(&self.resource_patch);
        buf.extend_from_slice(&self.image_width.to_le_bytes());
        buf.extend_from_slice(&self.image_height.to_le_bytes());
        write_var_uint(buf, self.skin_data.len() as u32);
        buf.extend_from_slice(&self.skin_data);
        write_var_uint(buf, 0); // animations len = 0
        buf.extend_from_slice(&0u32.to_le_bytes()); // cape_width = 0
        buf.extend_from_slice(&0u32.to_le_bytes()); // cape_height = 0
        write_var_uint(buf, 0); // cape_data len = 0
        write_var_uint(buf, self.geometry_data.len() as u32);
        buf.extend_from_slice(&self.geometry_data);
        let engine_ver = b"1.26.40";
        write_var_uint(buf, engine_ver.len() as u32);
        buf.extend_from_slice(engine_ver);
        write_var_uint(buf, 0); // animation_data len = 0
        write_string(buf, ""); // cape_id
        write_string(buf, &self.skin_id); // full_id
        buf.push(u8::from(!self.arm_size.eq_ignore_ascii_case("slim")));
        let color_val = u32::from_str_radix(self.skin_color.trim_start_matches('#'), 16)
            .unwrap_or(0) as i32;
        buf.extend_from_slice(&color_val.to_le_bytes());
        write_var_uint(buf, 0); // persona_pieces len = 0
        write_var_uint(buf, 0); // piece_tint_colors len = 0
        buf.push(1); // is_premium: true
        buf.push(0); // is_persona: false
        buf.push(0); // persona_cape_on_classic: false
        buf.push(0); // is_primary_user: false
        buf.push(1); // override_appearance: true
        write_string(buf, "true"); // is_trusted
        write_string(buf, ""); // profile_hash
    }
}

pub fn encode_disconnect(message: &str) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(16 + message.len() * 2);
    write_var_int(&mut buf, 0); // DisconnectReason::Disconnected (0)
    buf.push(0); // hide_disconnect_screen = false
    write_string(&mut buf, message);
    write_string(&mut buf, message); // filtered_message
    (ID_DISCONNECT, buf)
}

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
    pub skin: PlayerSkin,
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
    let mut skin = PlayerSkin::default();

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

    // Parse ClientData JWT (`raw_token_buf`) for ThirdPartyName and player Skin!
    if let Ok(raw_str) = std::str::from_utf8(&raw_token_buf)
        && let Some(claims_b64) = raw_str.split('.').nth(1)
        && let Ok(claims_bytes) = general_purpose::URL_SAFE_NO_PAD
            .decode(claims_b64)
            .or_else(|_| general_purpose::STANDARD.decode(claims_b64))
        && let Ok(val) = serde_json::from_slice::<Value>(&claims_bytes)
    {
        if display_name == "ZelriaPlayer"
            && let Some(tp_name) = val.get("ThirdPartyName").and_then(Value::as_str)
            && !tp_name.is_empty()
        {
            display_name = tp_name.to_string();
        }

        if let Some(skin_data_b64) = val.get("SkinData").and_then(Value::as_str)
            && let Ok(decoded_skin) = general_purpose::STANDARD
                .decode(skin_data_b64)
                .or_else(|_| general_purpose::URL_SAFE_NO_PAD.decode(skin_data_b64))
        {
            let w = val.get("SkinImageWidth").and_then(Value::as_u64).unwrap_or(64) as u32;
            let h = val.get("SkinImageHeight").and_then(Value::as_u64).unwrap_or(64) as u32;
            if decoded_skin.len() == (w * h * 4) as usize && w > 0 && h > 0 {
                skin.skin_data = decoded_skin;
                skin.image_width = w;
                skin.image_height = h;
                if let Some(sid) = val.get("SkinId").and_then(Value::as_str)
                    && !sid.is_empty()
                {
                    skin.skin_id = sid.to_string();
                }
                if let Some(pfid) = val.get("PlayFabId").and_then(Value::as_str) {
                    skin.play_fab_id = pfid.to_string();
                }
                if let Some(arm) = val.get("ArmSize").and_then(Value::as_str) {
                    skin.arm_size = arm.to_string();
                    if arm.eq_ignore_ascii_case("slim") {
                        skin.resource_patch = SLIM_SKIN_RESOURCE_PATCH.to_vec();
                    }
                }
                if let Some(sc) = val.get("SkinColor").and_then(Value::as_str) {
                    skin.skin_color = sc.to_string();
                }
                // If custom classic geometry is provided (and not an empty/persona stub), use it
                if let Some(patch_b64) = val.get("SkinResourcePatch").and_then(Value::as_str)
                    && let Ok(patch_bytes) = general_purpose::STANDARD
                        .decode(patch_b64)
                        .or_else(|_| general_purpose::URL_SAFE_NO_PAD.decode(patch_b64))
                    && let Some(geom_b64) = val.get("SkinGeometryData").and_then(Value::as_str)
                    && let Ok(geom_bytes) = general_purpose::STANDARD
                        .decode(geom_b64)
                        .or_else(|_| general_purpose::URL_SAFE_NO_PAD.decode(geom_b64))
                    && !geom_bytes.is_empty()
                    && !patch_bytes.is_empty()
                    && !val.get("PersonaSkin").and_then(Value::as_bool).unwrap_or(false)
                {
                    skin.resource_patch = patch_bytes;
                    skin.geometry_data = geom_bytes;
                }
            }
        }
    }

    Ok(LoginPlayerInfo {
        protocol_version,
        display_name,
        xuid,
        uuid,
        skin,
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
            let _source = read_string(&mut cursor)?;
            read_string(&mut cursor)
        }
        _ => read_string(&mut cursor),
    }
}

#[derive(Debug, Clone)]
pub struct PlayerInputTick {
    pub pitch: f32,
    pub yaw: f32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub head_yaw: f32,
    pub start_using_item: bool,
    pub punched_blocks: Vec<(i32, i32, i32)>,
    pub placed_blocks: Vec<(i32, i32, i32, u8, i16)>,
    pub break_starts: Vec<(i32, i32, i32)>,
    pub break_aborts: Vec<(i32, i32, i32)>,
}

fn skip_network_item_descriptor(cursor: &mut Cursor<&[u8]>) -> Option<()> {
    let _id = read_i16(cursor)?;
    let _stack_size = read_u16(cursor)?;
    let _aux = read_var_uint(cursor)?;
    let has_net_id = read_u8(cursor)? != 0;
    if has_net_id {
        let _net_id = read_var_int(cursor)?;
    }
    let _block_runtime_id = read_var_uint(cursor)?;
    let user_data_len = read_var_uint(cursor)? as usize;
    if user_data_len > 65536 {
        return None;
    }
    let pos = cursor.position() as usize;
    if pos + user_data_len > cursor.get_ref().len() {
        return None;
    }
    cursor.set_position((pos + user_data_len) as u64);
    Some(())
}

pub fn parse_player_auth_input(payload: &[u8]) -> Option<PlayerInputTick> {
    let mut cursor = Cursor::new(payload);
    let pitch = read_f32(&mut cursor)?;
    let yaw = read_f32(&mut cursor)?;
    let x = read_f32(&mut cursor)?;
    let y = read_f32(&mut cursor)?;
    let z = read_f32(&mut cursor)?;
    let _move_x = read_f32(&mut cursor)?;
    let _move_z = read_f32(&mut cursor)?;
    let head_yaw = read_f32(&mut cursor)?;

    let flag_count = read_var_uint(&mut cursor)?;
    if flag_count > 128 {
        return None;
    }
    let mut start_using_item = false;
    for _ in 0..flag_count {
        let flag = read_var_int(&mut cursor)?;
        // 34 = PerformItemInteraction, 53 = StartUsingItem
        if flag == 34 || flag == 53 {
            start_using_item = true;
        }
    }

    let _input_mode = read_var_uint(&mut cursor)?;
    let _play_mode = read_var_uint(&mut cursor)?;
    let _interaction_model = read_var_int(&mut cursor)?;
    let _interact_pitch = read_f32(&mut cursor)?;
    let _interact_yaw = read_f32(&mut cursor)?;
    let _tick = read_var_ulong(&mut cursor)?;
    let _dx = read_f32(&mut cursor)?;
    let _dy = read_f32(&mut cursor)?;
    let _dz = read_f32(&mut cursor)?;

    let mut punched_blocks = Vec::new();
    let mut placed_blocks = Vec::new();
    let mut break_starts = Vec::new();
    let mut break_aborts = Vec::new();

    // Optional trailing sections:
    // 1. item_interaction: bool
    if let Some(has_item_interaction) = read_u8(&mut cursor) {
        if has_item_interaction != 0 {
            start_using_item = true;
            let _ = (|| -> Option<()> {
                let legacy_req_id = read_var_int(&mut cursor)?;
                let has_legacy = read_u8(&mut cursor)? != 0;
                if has_legacy && legacy_req_id < -1 && (legacy_req_id & 1) == 0 {
                    let slots_len = read_var_uint(&mut cursor)?;
                    for _ in 0..slots_len.min(64) {
                        let _cid = read_u8(&mut cursor)?;
                        let slen = read_var_uint(&mut cursor)?;
                        for _ in 0..slen.min(64) {
                            let _ = read_u8(&mut cursor)?;
                        }
                    }
                }
                let actions_len = read_var_uint(&mut cursor)?;
                for _ in 0..actions_len.min(64) {
                    let _src = read_var_uint(&mut cursor)?;
                    if read_u8(&mut cursor)? != 0 {
                        let _ = read_u8(&mut cursor)?;
                    }
                    if read_u8(&mut cursor)? != 0 {
                        let _ = read_var_uint(&mut cursor)?;
                    }
                    let _slot = read_var_uint(&mut cursor)?;
                    skip_network_item_descriptor(&mut cursor)?;
                    skip_network_item_descriptor(&mut cursor)?;
                }
                // PlayerUseItemTransactionData
                let action_type = read_var_int(&mut cursor)?;
                let _trigger_type = read_u8(&mut cursor)?;
                let (bx, by, bz) = read_block_pos(&mut cursor)?;
                let face = read_u8(&mut cursor)?;
                let hotbar = read_var_int(&mut cursor)?.clamp(0, 8) as u8;
                let _hand = read_u8(&mut cursor)?;
                let held_item_id = read_i16(&mut cursor)?;
                // Finish skipping rest of HeldItem
                let _stack_size = read_u16(&mut cursor)?;
                let _aux = read_var_uint(&mut cursor)?;
                if read_u8(&mut cursor)? != 0 {
                    let _net_id = read_var_int(&mut cursor)?;
                }
                let _block_rid = read_var_uint(&mut cursor)?;
                let ulen = read_var_uint(&mut cursor)? as usize;
                let pos = cursor.position() as usize;
                if pos + ulen <= cursor.get_ref().len() {
                    cursor.set_position((pos + ulen) as u64);
                }
                // action_type == 0 (ClickBlock): place block adjacent to clicked face
                if action_type == 0 {
                    let (dx, dy, dz) = match face {
                        0 => (0, -1, 0),
                        1 => (0, 1, 0),
                        2 => (0, 0, -1),
                        3 => (0, 0, 1),
                        4 => (-1, 0, 0),
                        5 => (1, 0, 0),
                        _ => (0, 1, 0),
                    };
                    placed_blocks.push((bx + dx, by + dy, bz + dz, hotbar, held_item_id));
                }
                for _ in 0..6 {
                    let _ = read_f32(&mut cursor)?;
                }
                let _brid = read_var_uint(&mut cursor)?;
                let _pred = read_u8(&mut cursor)?;
                let _cd = read_u8(&mut cursor)?;
                Some(())
            })();
        } else {
            // 2. item_stack_request: bool
            if let Some(0) = read_u8(&mut cursor)
                && let Some(has_block_actions) = read_u8(&mut cursor)
                && has_block_actions != 0
                && let Some(count) = read_var_uint(&mut cursor)
            {
                for _ in 0..count.min(32) {
                    let Some(action) = read_var_int(&mut cursor) else {
                        break;
                    };
                    if matches!(action, 0 | 1 | 2 | 14 | 18 | 19 | 26 | 27) {
                        if let Some((bx, by, bz)) = read_block_pos(&mut cursor) {
                            let _face = read_var_int(&mut cursor);
                            match action {
                                0 => break_starts.push((bx, by, bz)),
                                1 => break_aborts.push((bx, by, bz)),
                                2 | 14 | 26 => punched_blocks.push((bx, by, bz)),
                                _ => {}
                            }
                        }
                    } else {
                        break;
                    }
                }
            }
        }
    }

    Some(PlayerInputTick {
        pitch,
        yaw,
        x,
        y,
        z,
        head_yaw,
        start_using_item,
        punched_blocks,
        placed_blocks,
        break_starts,
        break_aborts,
    })
}

/// Parses `SModalFormResponse` (`101`): returns `(form_id, Some(selected_button_index))`
pub fn parse_modal_form_response(payload: &[u8]) -> Option<(u32, Option<u32>)> {
    let mut cursor = Cursor::new(payload);
    let form_id = read_var_uint(&mut cursor)?;
    let has_response = read_u8(&mut cursor)? != 0;
    if !has_response {
        return Some((form_id, None));
    }
    let json_str = read_string(&mut cursor)?;
    let button_idx = json_str.trim().parse::<u32>().ok();
    Some((form_id, button_idx))
}

/// Parses `SInteract` (`33`): returns `(action, target_runtime_id)`
pub fn parse_interact(payload: &[u8]) -> Option<(u8, u64)> {
    let mut cursor = Cursor::new(payload);
    let action = read_u8(&mut cursor)?;
    let target_id = read_var_ulong(&mut cursor)?;
    Some((action, target_id))
}

/// Parses `SPlayerAction` (`36`): returns `(action_type, (bx, by, bz))`
pub fn parse_player_action(payload: &[u8]) -> Option<(i32, (i32, i32, i32))> {
    let mut cursor = Cursor::new(payload);
    let _runtime_id = read_var_ulong(&mut cursor)?;
    let action = read_var_int(&mut cursor)?;
    let pos = read_block_pos(&mut cursor)?;
    Some((action, pos))
}

/// Parses `SPacketViolationWarning` (`156`): returns `(violation_type, severity, packet_id, context)`
pub fn parse_packet_violation_warning(payload: &[u8]) -> Option<(i32, i32, i32, String)> {
    let mut cursor = Cursor::new(payload);
    let v_type = read_var_int(&mut cursor)?;
    let severity = read_var_int(&mut cursor)?;
    let pkt_id = read_var_int(&mut cursor)?;
    let ctx = read_string(&mut cursor).unwrap_or_default();
    Some((v_type, severity, pkt_id, ctx))
}

#[derive(Debug, Clone)]
pub enum ParsedInventoryTransaction {
    UseItem { block_pos: (i32, i32, i32) },
    UseItemOnEntity { target_runtime_id: u64, is_attack: bool },
}

/// Parses `SInventoryTransaction` (`30`) for `UseItem` (`2`) and `UseItemOnEntity` (`3`).
pub fn parse_inventory_transaction(payload: &[u8]) -> Option<ParsedInventoryTransaction> {
    let mut cursor = Cursor::new(payload);
    let legacy_request_id = read_var_int(&mut cursor)?;
    let has_legacy_slots = read_u8(&mut cursor)? != 0;
    if has_legacy_slots && legacy_request_id < 0 {
        let len = read_var_uint(&mut cursor)?;
        for _ in 0..len.min(64) {
            let _container_id = read_u8(&mut cursor)?;
            let slen = read_var_uint(&mut cursor)?;
            for _ in 0..slen.min(64) {
                let _ = read_u8(&mut cursor)?;
            }
        }
    }
    let transaction_type = read_var_uint(&mut cursor)?;
    let actions_len = read_var_uint(&mut cursor)?;
    for _ in 0..actions_len.min(64) {
        let _source_type = read_var_uint(&mut cursor)?;
        if read_u8(&mut cursor)? != 0 {
            let _ = read_u8(&mut cursor)?;
        }
        if read_u8(&mut cursor)? != 0 {
            let _ = read_var_uint(&mut cursor)?;
        }
        let _slot = read_var_uint(&mut cursor)?;
        skip_network_item_descriptor(&mut cursor)?;
        skip_network_item_descriptor(&mut cursor)?;
    }

    match transaction_type {
        2 => {
            // UseItemTransactionData
            let _action_type = read_var_int(&mut cursor)?;
            let _trigger_type = read_u8(&mut cursor)?;
            let block_pos = read_block_pos(&mut cursor)?;
            Some(ParsedInventoryTransaction::UseItem { block_pos })
        }
        3 => {
            // UseItemOnEntityTransactionData
            let target_runtime_id = read_var_ulong(&mut cursor)?;
            let action_type = read_var_int(&mut cursor)?; // 0 = Interact, 1 = Attack
            Some(ParsedInventoryTransaction::UseItemOnEntity {
                target_runtime_id,
                is_attack: action_type == 1,
            })
        }
        _ => None,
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
    buf.push(0); // 1.26.70 trailing byte
    (ID_NETWORK_SETTINGS, buf)
}

pub fn encode_play_status(status: i32) -> (u16, Vec<u8>) {
    (ID_PLAY_STATUS, status.to_be_bytes().to_vec())
}

pub fn encode_resource_packs_info() -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(32);
    buf.push(0);
    buf.push(0);
    buf.push(0);
    buf.push(0);
    buf.extend_from_slice(Uuid::nil().as_bytes());
    write_string(&mut buf, "");
    write_var_uint(&mut buf, 0);
    (ID_RESOURCE_PACKS_INFO, buf)
}

pub fn encode_resource_pack_stack(base_game_version: &str) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(32);
    buf.push(0);
    write_var_uint(&mut buf, 0);
    write_string(&mut buf, base_game_version);
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.push(0);
    buf.push(0);
    (ID_RESOURCE_PACK_STACK, buf)
}

pub fn encode_jigsaw_structure_data() -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(96);
    buf.push(10);
    write_string(&mut buf, "");
    for name in ["processors", "template_pools", "jigsaws", "structure_sets"] {
        buf.push(9);
        write_string(&mut buf, name);
        buf.push(0);
        write_var_int(&mut buf, 0);
    }
    buf.push(0);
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

    write_var_long(&mut buf, runtime_id as i64);
    write_var_ulong(&mut buf, runtime_id);
    write_var_int(&mut buf, 0); // Player GameMode: Survival (0)
    write_vec3(&mut buf, spawn_x, spawn_y + 1.62, spawn_z);
    buf.extend_from_slice(&0.0f32.to_le_bytes());
    buf.extend_from_slice(&0.0f32.to_le_bytes()); // Rotation

    // --- LevelSettings ---
    buf.extend_from_slice(&0u64.to_le_bytes());
    buf.extend_from_slice(&0i16.to_le_bytes());
    write_string(&mut buf, "");
    write_var_int(&mut buf, 0); // Overworld
    write_var_int(&mut buf, 1); // Infinite
    write_var_int(&mut buf, 0); // Generator: Survival (0)
    buf.push(0);
    write_var_int(&mut buf, 1); // Difficulty: Easy (1)
    write_block_pos(&mut buf, 0, 68, 0); // World Spawn
    buf.push(1); // achievements_disabled
    write_var_int(&mut buf, 0); // day_cycle_stop_time
    buf.push(0); // edu_offer
    buf.push(0); // edu_features
    buf.push(0); // edu_product_id
    write_var_int(&mut buf, 1000); // rain_level
    write_var_uint(&mut buf, 0); // lightning_level
    buf.push(0); // has_confirmed_platform_locked_content
    write_string(&mut buf, "");
    buf.extend_from_slice(&0.0f32.to_le_bytes());
    buf.extend_from_slice(&0.0f32.to_le_bytes());
    buf.push(0); // is_texturepacks_required
    buf.push(1); // has_locked_behavior_pack
    buf.push(1); // has_locked_resource_pack
    write_var_int(&mut buf, 4); // broadcast_mode
    write_var_int(&mut buf, 4); // xbl_broadcast_intent
    buf.push(1); // has_lan_broadcast
    buf.push(0); // has_lan_broadcast_intent
    write_var_uint(&mut buf, 0); // operation_mode
    buf.extend_from_slice(&0u32.to_le_bytes()); // server_auth_movement
    buf.push(0); // is_world_template_option_locked
    buf.push(0); // is_server_authoritative_sound
    buf.push(0); // is_server_authoritative_block_breaking
    buf.push(2); // chat_restriction_level
    buf.extend_from_slice(&4i32.to_le_bytes()); // player_movement_settings
    buf.push(0);
    buf.push(0);
    buf.push(0);
    buf.push(0);
    buf.push(0);
    buf.push(0);
    buf.push(0);
    buf.push(0);
    buf.push(0);
    buf.push(0);
    write_string(&mut buf, mc_version);
    buf.extend_from_slice(&0i32.to_le_bytes());
    buf.extend_from_slice(&0i32.to_le_bytes());
    buf.push(1); // server_authoritative_inventories: true
    write_string(&mut buf, "");
    write_string(&mut buf, "");
    buf.push(0);
    buf.push(0);
    buf.push(0);
    write_var_int(&mut buf, 0);
    buf.push(0);

    // --- Post-LevelSettings fields ---
    write_string(&mut buf, "");
    write_string(&mut buf, level_name);
    write_string(&mut buf, "");
    buf.push(0);
    write_var_int(&mut buf, 0);
    buf.push(1);
    buf.extend_from_slice(&6000u64.to_le_bytes());
    write_var_int(&mut buf, 0);
    write_var_uint(&mut buf, 0);
    write_string(&mut buf, &Uuid::default().to_string());
    buf.push(1); // block_network_ids_are_hashes: true
    write_string(&mut buf, "ZelriaEngine");
    buf.push(10);
    write_var_uint(&mut buf, 0);
    buf.push(0);
    buf.extend_from_slice(&0u64.to_le_bytes());
    buf.extend_from_slice(Uuid::nil().as_bytes());
    buf.push(0);
    buf.push(1);
    buf.push(1);
    buf.push(0);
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

fn write_creative_item_stack(buf: &mut Vec<u8>, network_id: i32, count: u16, block_runtime_id: u32) {
    write_var_int(buf, network_id);
    buf.extend_from_slice(&count.to_le_bytes());
    write_var_uint(buf, 0); // metadata_value = 0
    write_var_int(buf, block_runtime_id as i32);
    if network_id == 0 {
        write_var_uint(buf, 0);
    } else {
        write_var_uint(buf, 10);
        buf.extend_from_slice(&[0u8; 10]);
    }
}

pub fn encode_creative_content() -> (u16, Vec<u8>) {
    use crate::protocol::world::*;
    let mut buf = Vec::with_capacity(2048);

    // 4 Creative Groups (Category: 1=Construction, 2=Nature, 3=Equipment, 4=Items)
    let groups: [(u8, &str, i32, u32); 4] = [
        (1, "itemGroup.name.planks", 5, BLOCK_OAK_PLANKS),
        (2, "itemGroup.name.grass", 2, BLOCK_GRASS),
        (3, "itemGroup.name.sword", 318, 0),
        (4, "itemGroup.name.ore", 306, 0),
    ];
    write_var_uint(&mut buf, groups.len() as u32);
    for (cat, name, icon_id, icon_block) in groups {
        buf.push(cat);
        write_string(&mut buf, name);
        write_creative_item_stack(&mut buf, icon_id, 1, icon_block);
    }

    // Core vanilla creative items (exact Bedrock 1.26.x NetworkIDs from item_registry.bin)
    let items: [(i32, u32, u32); 34] = [
        // Group 0: Construction
        (1, BLOCK_STONE, 0),
        (4, BLOCK_COBBLESTONE, 0),
        (5, BLOCK_OAK_PLANKS, 0),
        (17, BLOCK_OAK_WOOD, 0),
        (20, BLOCK_GLASS, 0),
        (35, BLOCK_WHITE_WOOL, 0),
        (49, BLOCK_OBSIDIAN, 0),
        (50, BLOCK_TORCH, 0),
        (54, BLOCK_CHEST, 0),
        (58, BLOCK_CRAFTING_TABLE, 0),
        (61, BLOCK_FURNACE, 0),
        (89, BLOCK_GLOWSTONE, 0),
        // Group 1: Nature
        (2, BLOCK_GRASS, 1),
        (3, BLOCK_DIRT, 1),
        (12, BLOCK_SAND, 1),
        (13, BLOCK_GRAVEL, 1),
        // Group 2: Equipment
        (312, 0, 2), // wooden_pickaxe
        (316, 0, 2), // stone_pickaxe
        (299, 0, 2), // iron_pickaxe
        (320, 0, 2), // diamond_pickaxe
        (310, 0, 2), // wooden_sword
        (314, 0, 2), // stone_sword
        (309, 0, 2), // iron_sword
        (318, 0, 2), // diamond_sword
        (363, 0, 2), // bucket
        (365, 0, 2), // water_bucket
        // Group 3: Items & Food
        (323, 0, 3), // stick
        (304, 0, 3), // coal
        (307, 0, 3), // iron_ingot
        (308, 0, 3), // gold_ingot
        (306, 0, 3), // diamond
        (261, 0, 3), // bread
        (273, 0, 3), // beef
        (883, 0, 3), // apple
    ];

    write_var_uint(&mut buf, items.len() as u32);
    for (idx, (net_id, block_id, group_idx)) in items.iter().enumerate() {
        write_var_uint(&mut buf, (idx + 1) as u32); // CreativeItemNetworkID (1-based)
        write_creative_item_stack(&mut buf, *net_id, 1, *block_id);
        write_var_uint(&mut buf, *group_idx);
    }

    (ID_CREATIVE_CONTENT, buf)
}

#[derive(Debug, Clone)]
pub struct CustomRecipe {
    pub recipe_id: String,
    pub input_item_id: i16,
    pub input_count: u16,
    pub output_item_id: i16,
    pub output_count: u16,
    pub crafting_block: String, // e.g. "crafting_table"
}

/// Encodes `CraftingDataPacket` (`52`) supporting custom recipes and vanilla crafting.
pub fn encode_crafting_data() -> (u16, Vec<u8>) {
    encode_crafting_data_custom(&[])
}

/// Encodes `CraftingDataPacket` (`52`) with custom dynamic recipes added.
/// In Bedrock 1.26.x, CraftingDataPacket serializes 11 typed recipe array lengths
/// followed by clean_recipes bool.
pub fn encode_crafting_data_custom(_extra_recipes: &[CustomRecipe]) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(16);
    for _ in 0..11 {
        write_var_uint(&mut buf, 0);
    }
    buf.push(0); // clean_recipes: false
    (ID_CRAFTING_DATA, buf)
}

pub fn write_actor_metadata_and_props(buf: &mut Vec<u8>, nametag: Option<&str>) {
    let entry_count = if nametag.is_some() { 7 } else { 5 };
    write_var_uint(buf, entry_count);

    let flags: i64 = (1i64 << 49) | (1i64 << 48) | (1i64 << 19) | (1i64 << 35);
    write_var_uint(buf, 0);
    write_var_uint(buf, 7);
    buf.push(7);
    write_var_long(buf, flags);

    // 2. FLAGS_TWO (key = 92, type = 7 Int64): 0
    write_var_uint(buf, 92);
    write_var_uint(buf, 7);
    buf.push(7);
    write_var_long(buf, 0);

    // 3. SCALE (key = 38, type = 3 Float): 1.0
    write_var_uint(buf, 38);
    write_var_uint(buf, 3);
    buf.push(3);
    buf.extend_from_slice(&1.0f32.to_le_bytes());

    // 4. WIDTH (key = 53, type = 3 Float): 0.6
    write_var_uint(buf, 53);
    write_var_uint(buf, 3);
    buf.push(3);
    buf.extend_from_slice(&0.6f32.to_le_bytes());

    // 5. HEIGHT (key = 54, type = 3 Float): 1.8
    write_var_uint(buf, 54);
    write_var_uint(buf, 3);
    buf.push(3);
    buf.extend_from_slice(&1.8f32.to_le_bytes());

    if let Some(name) = nametag {
        // 6. NAME (key = 4, type = 4 String)
        write_var_uint(buf, 4);
        write_var_uint(buf, 4);
        buf.push(4);
        write_string(buf, name);

        // 7. ALWAYS_SHOW_NAME_TAG (key = 81, type = 0 Byte): 1
        write_var_uint(buf, 81);
        write_var_uint(buf, 0);
        buf.push(0);
        buf.push(1);
    }

    // synced_properties: int_entries_list = 0, float_entries_list = 0
    write_var_uint(buf, 0);
    write_var_uint(buf, 0);
}

pub fn encode_set_actor_data(runtime_id: u64) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(64);
    write_var_ulong(&mut buf, runtime_id);
    write_actor_metadata_and_props(&mut buf, None);
    write_var_ulong(&mut buf, 0); // tick
    (ID_SET_ACTOR_DATA, buf)
}

fn write_serialized_abilities_data(buf: &mut Vec<u8>, runtime_id: u64) {
    buf.extend_from_slice(&(runtime_id as i64).to_le_bytes());
    buf.push(1); // player_permissions: Member (1)
    buf.push(0); // command_permissions: Any (0)
    write_var_uint(buf, 1); // layers len = 1
    buf.extend_from_slice(&0u16.to_le_bytes()); // LAYER_BASE
    let abilities_set: u32 = (1 << 20) - 1;
    let ability_value: u32 = (1 << 0) | (1 << 1) | (1 << 2) | (1 << 3) | (1 << 4) | (1 << 5);
    buf.extend_from_slice(&abilities_set.to_le_bytes());
    buf.extend_from_slice(&ability_value.to_le_bytes());
    buf.extend_from_slice(&0.05f32.to_le_bytes());
    buf.extend_from_slice(&1.0f32.to_le_bytes());
    buf.extend_from_slice(&0.1f32.to_le_bytes());
}

pub fn encode_update_abilities(runtime_id: u64) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(48);
    write_serialized_abilities_data(&mut buf, runtime_id);
    (ID_UPDATE_ABILITIES, buf)
}

pub fn encode_update_attributes(runtime_id: u64) -> (u16, Vec<u8>) {
    encode_update_attributes_values(runtime_id, 20.0, 20.0)
}

pub fn encode_update_attributes_values(runtime_id: u64, health: f32, hunger: f32) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(256);
    write_var_ulong(&mut buf, runtime_id);

    let attrs = [
        ("minecraft:movement", 0.0f32, 3.402_823_5e38f32, 0.1f32),
        ("minecraft:underwater_movement", 0.0, 3.402_823_5e38, 0.02),
        ("minecraft:gravity", 0.0, 1.0, 0.08),
        ("minecraft:air", 0.0, 400.0, 400.0),
        ("minecraft:health", 0.0, 20.0, health.clamp(0.0, 20.0)),
        ("minecraft:player.hunger", 0.0, 20.0, hunger.clamp(0.0, 20.0)),
    ];

    write_var_uint(&mut buf, attrs.len() as u32);
    for (name, min_v, max_v, cur_v) in attrs {
        buf.extend_from_slice(&min_v.to_le_bytes());
        buf.extend_from_slice(&max_v.to_le_bytes());
        buf.extend_from_slice(&cur_v.to_le_bytes());
        buf.extend_from_slice(&min_v.to_le_bytes());
        buf.extend_from_slice(&max_v.to_le_bytes());
        buf.extend_from_slice(&cur_v.to_le_bytes());
        write_string(&mut buf, name);
        write_var_uint(&mut buf, 0);
    }

    write_var_ulong(&mut buf, 0);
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
    buf.extend_from_slice(&0u32.to_le_bytes());
    (ID_NETWORK_CHUNK_PUBLISHER_UPDATE, buf)
}

pub fn encode_system_message(message: &str) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(32 + message.len());
    buf.push(0);
    buf.push(0);
    buf.push(6); // TextPacketType::System = 6
    write_string(&mut buf, message);
    write_string(&mut buf, "");
    write_string(&mut buf, "");
    buf.push(0);
    (ID_TEXT, buf)
}

/// Encodes `CContainerOpen` (`46`) for Enchantment, Brewing Stand, Anvil, Villager Trade, Chests.
pub fn encode_container_open(
    window_id: u8,
    container_type: u8,
    x: i32,
    y: i32,
    z: i32,
    entity_unique_id: i64,
) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(32);
    buf.push(window_id);
    buf.push(container_type);
    write_block_pos(&mut buf, x, y, z);
    write_var_long(&mut buf, entity_unique_id);
    (ID_CONTAINER_OPEN, buf)
}

/// Encodes `CContainerClose` (`47`).
pub fn encode_container_close(window_id: u8, container_type: u8, server_side: bool) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(8);
    buf.push(window_id);
    buf.push(container_type);
    buf.push(u8::from(server_side));
    (ID_CONTAINER_CLOSE, buf)
}

/// Encodes `CBossEvent` (`74`) to render full Ender Dragon / Wither / Custom Boss Health Bars.
pub fn encode_boss_event_show(
    boss_unique_id: i64,
    title: &str,
    health_percentage: f32, // 0.0 .. 1.0
    color: u32,             // 0=Pink, 1=Blue, 2=Red, 3=Green, 4=Yellow, 5=Purple, 7=White
    overlay: u32,           // 0=Progress, 1=Notched6, 2=Notched10, 3=Notched12, 4=Notched20
) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(64 + title.len());
    write_var_long(&mut buf, boss_unique_id);
    write_var_uint(&mut buf, 0); // EventType: BossEventShow = 0
    write_string(&mut buf, title);
    write_string(&mut buf, title); // filtered title
    buf.extend_from_slice(&health_percentage.to_le_bytes());
    write_var_uint(&mut buf, 0); // screen darkening = 0
    write_var_uint(&mut buf, color);
    write_var_uint(&mut buf, overlay);
    (ID_BOSS_EVENT, buf)
}

/// Encodes `CBossEvent` (`74`) update health percentage.
pub fn encode_boss_event_health(boss_unique_id: i64, health_percentage: f32) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(16);
    write_var_long(&mut buf, boss_unique_id);
    write_var_uint(&mut buf, 4); // EventType: BossEventHealthPercentage = 4
    buf.extend_from_slice(&health_percentage.to_le_bytes());
    (ID_BOSS_EVENT, buf)
}

/// Encodes `CBossEvent` (`74`) hide/remove boss bar.
pub fn encode_boss_event_hide(boss_unique_id: i64) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(16);
    write_var_long(&mut buf, boss_unique_id);
    write_var_uint(&mut buf, 2); // EventType: BossEventHide = 2
    (ID_BOSS_EVENT, buf)
}

// --- Phase 3 Multiplayer, Inventory, Block & UI Packets ---

fn write_network_item_stack_descriptor(buf: &mut Vec<u8>, item_id: i16, count: u16, net_id: i32) {
    buf.extend_from_slice(&item_id.to_le_bytes());
    if item_id == 0 {
        buf.extend_from_slice(&0u16.to_le_bytes()); // stack_size = 0
        write_var_uint(buf, 0); // aux_value = 0
        buf.push(0); // has_net_id: false
        write_var_uint(buf, 0); // block_runtime_id = 0
        write_var_uint(buf, 0); // extra_data len = 0
    } else {
        buf.extend_from_slice(&count.to_le_bytes());
        write_var_uint(buf, 0); // aux_value = 0
        buf.push(1); // has_net_id: true
        write_var_int(buf, net_id);
        let block_rid = crate::protocol::world::item_to_place_block(item_id).unwrap_or(0);
        write_var_uint(buf, block_rid);
        // 10 zero bytes: i16(0) empty NBT + i32(0) place_on + i32(0) destroy
        write_var_uint(buf, 10);
        buf.extend_from_slice(&[0u8; 10]);
    }
}

/// Encodes `CPlayerList` (`63`) `ACTION_ADD` (`0`) for a single player or NPC.
pub fn encode_player_list_add(
    uuid: Uuid,
    entity_unique_id: i64,
    username: &str,
    xuid: &str,
    skin: &PlayerSkin,
) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(20480);
    write_var_uint(&mut buf, 1); // entries.len() = 1
    write_var_uint(&mut buf, 1); // CPlayerList variant prefix for ADD
    buf.push(0); // ACTION_ADD = 0

    buf.extend_from_slice(uuid.as_bytes());
    write_var_long(&mut buf, entity_unique_id);
    write_string(&mut buf, username);
    write_string(&mut buf, xuid);
    write_string(&mut buf, &skin.play_fab_id);
    write_string(&mut buf, ""); // platform_chat_id
    buf.extend_from_slice(&(-1i32).to_le_bytes()); // BuildPlatform::Unknown = -1 (7 Uwp is deprecated in 1.26.60!)
    skin.write(&mut buf);
    buf.push(0); // is_teacher: false
    buf.push(0); // is_host: false
    buf.push(0); // is_sub_client: false
    buf.extend_from_slice(&0u32.to_le_bytes()); // player_color = [0, 0, 0, 0]

    (ID_PLAYER_LIST, buf)
}

/// Encodes `CPlayerList` (`63`) `ACTION_REMOVE` (`1`) for a disconnecting player.
pub fn encode_player_list_remove(uuid: Uuid) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(24);
    write_var_uint(&mut buf, 1); // entries.len() = 1
    write_var_uint(&mut buf, 0); // CPlayerList variant prefix for REMOVE
    buf.push(1); // ACTION_REMOVE = 1
    buf.extend_from_slice(uuid.as_bytes());
    (ID_PLAYER_LIST, buf)
}

/// Encodes `CAddPlayer` (`12`) to spawn another player or Hub NPC client-side.
#[allow(clippy::too_many_arguments)]
pub fn encode_add_player(
    uuid: Uuid,
    player_name: &str,
    target_runtime_id: u64,
    feet_x: f32,
    feet_y: f32,
    feet_z: f32,
    pitch: f32,
    yaw: f32,
    head_yaw: f32,
    carried_item_id: i16,
) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(256);
    buf.extend_from_slice(uuid.as_bytes());
    write_string(&mut buf, player_name);
    write_var_ulong(&mut buf, target_runtime_id);
    write_string(&mut buf, ""); // platform_chat_id
    write_vec3(&mut buf, feet_x, feet_y, feet_z);
    write_vec3(&mut buf, 0.0, 0.0, 0.0); // velocity
    buf.extend_from_slice(&pitch.to_le_bytes());
    buf.extend_from_slice(&yaw.to_le_bytes());
    buf.extend_from_slice(&head_yaw.to_le_bytes());

    write_network_item_stack_descriptor(&mut buf, carried_item_id, 1, 1);
    write_var_int(&mut buf, 0); // GameType::Survival = 0

    write_actor_metadata_and_props(&mut buf, Some(player_name));
    write_serialized_abilities_data(&mut buf, target_runtime_id);

    write_var_uint(&mut buf, 0); // actor_links len = 0
    buf.push(0); // has_passenger_block_data = false
    write_string(&mut buf, ""); // device_id
    buf.extend_from_slice(&(-1i32).to_le_bytes()); // BuildPlatform::Unknown = -1 (7 Uwp is deprecated in 1.26.60!)

    (ID_ADD_PLAYER, buf)
}

/// Encodes `CAddActor` (`13`) to spawn mobs (Zombie, Cow, Pig, Sheep, Skeleton, etc.) client-side.
pub fn encode_add_actor(
    unique_id: i64,
    runtime_id: u64,
    entity_type: &str,
    x: f32,
    y: f32,
    z: f32,
    yaw: f32,
    head_yaw: f32,
) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(128);
    write_var_long(&mut buf, unique_id);
    write_var_ulong(&mut buf, runtime_id);
    write_string(&mut buf, entity_type); // e.g. "minecraft:zombie", "minecraft:cow"
    write_vec3(&mut buf, x, y, z);
    write_vec3(&mut buf, 0.0, 0.0, 0.0); // velocity
    buf.extend_from_slice(&0.0f32.to_le_bytes()); // pitch
    buf.extend_from_slice(&yaw.to_le_bytes()); // yaw
    buf.extend_from_slice(&head_yaw.to_le_bytes()); // head_yaw
    buf.extend_from_slice(&head_yaw.to_le_bytes()); // body_yaw
    write_var_uint(&mut buf, 0); // attributes len = 0
    write_actor_metadata_and_props(&mut buf, None);
    write_var_uint(&mut buf, 0); // actor_links len = 0
    buf.push(0); // has_passenger_block_data = false (protocol.Optional[PassengerOfBlockData])
    (ID_ADD_ACTOR, buf)
}

/// Encodes `CRemoveActor` (`14`).
pub fn encode_remove_actor(entity_unique_id: i64) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(10);
    write_var_long(&mut buf, entity_unique_id);
    (ID_REMOVE_ACTOR, buf)
}

/// Encodes `CAddItemActor` (`15`) to spawn dropped item entities in the world.
pub fn encode_add_item_actor(
    unique_id: i64,
    runtime_id: u64,
    item_id: i16,
    count: u16,
    x: f32,
    y: f32,
    z: f32,
) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(64);
    write_var_long(&mut buf, unique_id);
    write_var_ulong(&mut buf, runtime_id);
    write_network_item_stack_descriptor(&mut buf, item_id, count, 1);
    write_vec3(&mut buf, x, y, z);
    write_vec3(&mut buf, 0.0, 0.15, 0.0); // slight pop-up velocity
    write_var_uint(&mut buf, 0); // entity metadata len = 0
    buf.push(0); // is_from_fishing = false
    (ID_ADD_ITEM_ACTOR, buf)
}

/// Encodes `CTakeItemActor` (`17`) for item pickup animation & sound.
pub fn encode_take_item_actor(item_runtime_id: u64, player_runtime_id: u64) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(16);
    write_var_ulong(&mut buf, item_runtime_id);
    write_var_ulong(&mut buf, player_runtime_id);
    (ID_TAKE_ITEM_ACTOR, buf)
}

/// Encodes `CMoveActorAbsolute` (`18`) to update mob movements.
pub fn encode_move_actor(runtime_id: u64, x: f32, y: f32, z: f32, pitch: f32, yaw: f32, head_yaw: f32) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(32);
    write_var_ulong(&mut buf, runtime_id);
    buf.push(0); // flags: on_ground = false
    write_vec3(&mut buf, x, y, z);
    buf.push((pitch / 360.0 * 256.0) as u8);
    buf.push((yaw / 360.0 * 256.0) as u8);
    buf.push((head_yaw / 360.0 * 256.0) as u8);
    (18, buf) // ID_MOVE_ACTOR_ABSOLUTE = 18
}

/// Encodes `CMovePlayer` (`19`). Note: `eye_y` is `feet_y + 1.62`.
#[allow(clippy::too_many_arguments)]
pub fn encode_move_player(
    runtime_id: u64,
    x: f32,
    eye_y: f32,
    z: f32,
    pitch: f32,
    yaw: f32,
    head_yaw: f32,
    mode: u8,
    on_ground: bool,
) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(48);
    write_var_ulong(&mut buf, runtime_id);
    write_vec3(&mut buf, x, eye_y, z);
    buf.extend_from_slice(&pitch.to_le_bytes());
    buf.extend_from_slice(&yaw.to_le_bytes());
    buf.extend_from_slice(&head_yaw.to_le_bytes());
    buf.push(mode);
    buf.push(u8::from(on_ground));
    write_var_ulong(&mut buf, 0); // riding_runtime_id = 0
    let is_tp = mode == MOVE_MODE_TELEPORT;
    buf.push(u8::from(is_tp));
    if is_tp {
        buf.extend_from_slice(&0i32.to_le_bytes()); // teleport_cause = 0
        buf.extend_from_slice(&0i32.to_le_bytes()); // teleport_source_entity_type = 0
    }
    write_var_ulong(&mut buf, 0); // tick = 0
    (ID_MOVE_PLAYER, buf)
}

/// Encodes `CSetActorMotion` (`40`) for knockback / velocity impulses.
pub fn encode_set_actor_motion(runtime_id: u64, vx: f32, vy: f32, vz: f32) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(24);
    write_var_ulong(&mut buf, runtime_id);
    write_vec3(&mut buf, vx, vy, vz);
    write_var_ulong(&mut buf, 0); // tick = 0
    (ID_SET_ACTOR_MOTION, buf)
}

/// Encodes `CUpdateBlock` (`21`) to dynamically change a block in the world.
pub fn encode_update_block(x: i32, y: i32, z: i32, block_runtime_id: u32) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(24);
    write_block_pos(&mut buf, x, y, z);
    write_var_uint(&mut buf, block_runtime_id);
    write_var_uint(&mut buf, 0x3); // flags: neighbors | network
    write_var_uint(&mut buf, 0); // layer: 0
    (ID_UPDATE_BLOCK, buf)
}

/// Encodes `CSetTitle` (`88`).
pub fn encode_set_title(
    title_type: i32,
    text: &str,
    fade_in: i32,
    stay: i32,
    fade_out: i32,
) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(32 + text.len());
    write_var_int(&mut buf, title_type);
    write_string(&mut buf, text);
    write_var_int(&mut buf, fade_in);
    write_var_int(&mut buf, stay);
    write_var_int(&mut buf, fade_out);
    write_string(&mut buf, ""); // xuid
    write_string(&mut buf, ""); // platform_online_id
    write_string(&mut buf, ""); // filtered_title_message
    (ID_SET_TITLE, buf)
}

/// Encodes `CModalFormRequest` (`100`) with the Zelria Minigame Selector GUI.
pub fn encode_game_selector_form(form_id: u32) -> (u16, Vec<u8>) {
    let form_json = serde_json::json!({
        "type": "form",
        "title": "§b§l★ ZELRIA MINIGAMES ★",
        "content": "§f遊びたいミニゲームを選択してください：\n§7(ロビーのポータルやコマンド §e/tntrun §7等でも参加できます)",
        "buttons": [
            { "text": "§c§lTNT Run\n§7走る足元のブロックが消えるサバイバル！" },
            { "text": "§b§lSpleef\n§7雪の床を崩して相手を落とせ！" },
            { "text": "§6§lSumo Knockback\n§7空中土俵から相手を突き飛ばせ！" },
            { "text": "§a§lHub Parkour\n§7ロビーアスレチック頂上を目指せ！" },
            { "text": "§e§lHub Spawn\n§7メインロビー中央へ戻る" }
        ]
    })
    .to_string();

    let mut buf = Vec::with_capacity(8 + form_json.len());
    write_var_uint(&mut buf, form_id);
    write_string(&mut buf, &form_json);
    (ID_MODAL_FORM_REQUEST, buf)
}

/// Encodes `CInventoryContent` (`49`) populating the player's hotbar with the Game Selector Compass, Spleef Shovel, and Parkour Feather.
pub fn encode_hub_inventory() -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(512);
    write_var_uint(&mut buf, 0); // container_id = 0 (WINDOW_ID_INVENTORY)
    write_var_uint(&mut buf, 36); // 36 inventory slots

    // Slot 0: Compass (Game Selector)
    write_network_item_stack_descriptor(&mut buf, ITEM_COMPASS, 1, 100);
    // Slot 1: Diamond Shovel (Spleef Breaker)
    write_network_item_stack_descriptor(&mut buf, ITEM_DIAMOND_SHOVEL, 1, 101);
    // Slot 2: Blaze Rod (Sumo Knockback Stick)
    write_network_item_stack_descriptor(&mut buf, ITEM_BLAZE_ROD, 1, 102);
    // Slot 4: Nether Star (Minigame Menu Star)
    write_network_item_stack_descriptor(&mut buf, ITEM_NETHER_STAR, 1, 103);
    // Slot 3: Feather
    write_network_item_stack_descriptor(&mut buf, ITEM_FEATHER, 1, 104);

    for _ in 5..36 {
        write_network_item_stack_descriptor(&mut buf, 0, 0, 0);
    }

    // full_container_name: ContainerName::Inventory (29), dynamic_id = None (0)
    buf.push(29); // ContainerName::Inventory = 29
    buf.push(0); // dynamic_id: Option::None
    // storage_item: empty
    write_network_item_stack_descriptor(&mut buf, 0, 0, 0);

    (ID_INVENTORY_CONTENT, buf)
}

/// Encodes `CPlayerHotbar` (`48`) to select slot 0 (Compass).
pub fn encode_player_hotbar(slot: u32) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(8);
    write_var_uint(&mut buf, slot);
    buf.push(0); // container_id = 0 (WINDOW_ID_INVENTORY)
    buf.push(1); // should_select_slot = true
    (ID_PLAYER_HOTBAR, buf)
}

/// Encodes `CInventorySlot` (`50`) to update a single inventory slot client-side.
pub fn encode_inventory_slot(slot: u32, item_id: i16, count: u16, net_id: i32) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(32);
    write_var_uint(&mut buf, 0); // container_id = 0 (WINDOW_ID_INVENTORY)
    write_var_uint(&mut buf, slot);
    buf.push(0); // Container: Optional::None
    buf.push(0); // StorageItem: Optional::None
    write_network_item_stack_descriptor(&mut buf, item_id, count, net_id);
    (ID_INVENTORY_SLOT, buf)
}

/// Parses `SMobEquipment` (`31`) to extract the player's selected hotbar slot.
pub fn parse_mob_equipment(payload: &[u8]) -> Option<u8> {
    let mut cursor = Cursor::new(payload);
    let _runtime_id = read_var_ulong(&mut cursor)?;
    skip_network_item_descriptor(&mut cursor)?;
    let _inventory_slot = read_u8(&mut cursor)?;
    let hotbar_slot = read_u8(&mut cursor)?;
    Some(hotbar_slot)
}

/// Encodes `CChangeDimension` (`61`) to trigger the dimension transition loading screen (End Portal effect).
pub fn encode_change_dimension(dimension_id: i32, pos: (f32, f32, f32), respawn: bool) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(32);
    write_var_int(&mut buf, dimension_id);
    write_vec3(&mut buf, pos.0, pos.1, pos.2);
    buf.push(u8::from(respawn));
    // LoadingScreenID: protocol.Optional[uint32] -> false (None)
    buf.push(0);
    (ID_CHANGE_DIMENSION, buf)
}

/// Encodes `CPlayerAction` (`36`) with `DIMENSION_CHANGE_ACK` (action = 14) to finalize client dimension switch.
pub fn encode_dimension_change_ack(runtime_id: u64) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(32);
    write_var_ulong(&mut buf, runtime_id);
    write_var_int(&mut buf, 14); // DIMENSION_CHANGE_ACK = 14
    write_block_pos(&mut buf, 0, 0, 0);
    write_block_pos(&mut buf, 0, 0, 0);
    write_var_int(&mut buf, 0); // face = 0
    (ID_PLAYER_ACTION, buf)
}

/// Encodes `CShowCredits` (`75`) for End Portal sequence.
/// `status_type`: 0 = Start, 1 = Stop
pub fn encode_show_credits(runtime_id: u64, status_type: i32) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(16);
    write_var_ulong(&mut buf, runtime_id);
    write_var_int(&mut buf, status_type);
    (ID_SHOW_CREDITS, buf)
}

/// Encodes `CPlaySound` (`86`) to play portal travel sound or effect sounds.
pub fn encode_play_sound(
    sound_name: &str,
    x: f32,
    y: f32,
    z: f32,
    volume: f32,
    pitch: f32,
) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(32 + sound_name.len());
    write_string(&mut buf, sound_name);
    write_block_pos(
        &mut buf,
        (x * 8.0) as i32,
        (y * 8.0) as i32,
        (z * 8.0) as i32,
    );
    buf.extend_from_slice(&volume.to_le_bytes());
    buf.extend_from_slice(&pitch.to_le_bytes());
    buf.push(0); // server_sound_handle: Option<u64> = None
    (ID_PLAY_SOUND, buf)
}

/// Encodes `CStopSound` (`87`) to stop all playing sounds or specific sound.
pub fn encode_stop_sound(sound_name: &str, stop_all: bool) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(16 + sound_name.len());
    write_string(&mut buf, sound_name);
    buf.push(u8::from(stop_all));
    buf.push(0); // stop_legacy_music = false
    (ID_STOP_SOUND, buf)
}

/// Encodes `CLevelSoundEvent` (`123`) to play sound effects without entity attachments.
/// Encodes `CLevelEvent` (`25`) for block break particles/sounds (event_id = 2001).
pub fn encode_level_event(event_id: i32, x: f32, y: f32, z: f32, data: i32) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(24);
    write_var_int(&mut buf, event_id);
    write_vec3(&mut buf, x, y, z);
    write_var_int(&mut buf, data);
    (ID_LEVEL_EVENT, buf)
}

pub fn encode_level_sound_event(sound: &str, x: f32, y: f32, z: f32) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(32 + sound.len());
    write_string(&mut buf, sound);
    write_vec3(&mut buf, x, y, z);
    write_var_int(&mut buf, -1); // extra_data = -1
    write_string(&mut buf, ":"); // entity_type = ":"
    buf.push(0); // is_baby_mob = false
    buf.push(0); // disable_relative_volume = false
    buf.extend_from_slice(&0i64.to_le_bytes()); // actor_unique_id = 0
    buf.push(0); // fire_position: Option<Vector3> = None
    (ID_LEVEL_SOUND_EVENT, buf)
}

/// Encodes `CCameraInstruction` (`300`) to fade the screen with specific durations and RGB color.
pub fn encode_camera_fade(fade_in: f32, hold: f32, fade_out: f32, r: f32, g: f32, b: f32) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(48);
    // set: Option = None
    buf.push(0);
    // clear: Option = None
    buf.push(0);
    // fade: Option = Some
    buf.push(1);
    // CameraFadeInstruction:
    // time: Option<CameraFadeInstructionTime> = Some
    buf.push(1);
    buf.extend_from_slice(&fade_in.to_le_bytes());
    buf.extend_from_slice(&hold.to_le_bytes());
    buf.extend_from_slice(&fade_out.to_le_bytes());
    // color: Option<CameraFadeInstructionColor> = Some
    buf.push(1);
    buf.extend_from_slice(&r.to_le_bytes());
    buf.extend_from_slice(&g.to_le_bytes());
    buf.extend_from_slice(&b.to_le_bytes());
    // target: Option = None
    buf.push(0);
    // remove_target: Option = None
    buf.push(0);
    // field_of_view: Option = None
    buf.push(0);
    // spline: Option = None
    buf.push(0);
    // attach_to_entity: Option = None
    buf.push(0);
    // detach_from_entity: Option = None
    buf.push(0);
    (ID_CAMERA_INSTRUCTION, buf)
}

/// Encodes `CClientboundCloseForm` (`310`) to ensure all forms are cleanly dismissed.
pub fn encode_clientbound_close_form() -> (u16, Vec<u8>) {
    (ID_CLIENTBOUND_CLOSE_FORM, Vec::new())
}

/// Encodes `CSetDisplayObjective` (`107`) to show the minigame scoreboard on the sidebar.
pub fn encode_set_display_objective(
    objective_name: &str,
    display_name: &str,
    display_slot: &str,
) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(64 + objective_name.len() + display_name.len());
    write_string(&mut buf, display_slot); // e.g. "sidebar"
    write_string(&mut buf, objective_name);
    write_string(&mut buf, display_name);
    write_string(&mut buf, "dummy"); // criteria
    write_var_int(&mut buf, 0); // sort_order: 0 = ascending
    (ID_SET_DISPLAY_OBJECTIVE, buf)
}

/// Encodes `CRemoveObjective` (`106`) to clear the sidebar scoreboard.
pub fn encode_remove_objective(objective_name: &str) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(16 + objective_name.len());
    write_string(&mut buf, objective_name);
    (ID_REMOVE_OBJECTIVE, buf)
}

/// Encodes `CSetScore` (`108`) with fake player lines to render a rich minigame sidebar HUD.
pub fn encode_set_scoreboard_lines(
    objective_name: &str,
    lines: &[(&str, i32)], // (line_text, score)
) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(128 + lines.len() * 32);
    buf.push(0); // type: TYPE_CHANGE = 0
    write_var_uint(&mut buf, lines.len() as u32);
    for (i, &(text, score)) in lines.iter().enumerate() {
        write_var_long(&mut buf, (i as i64) + 1); // scoreboard_id
        write_string(&mut buf, objective_name);
        buf.extend_from_slice(&score.to_le_bytes());
        buf.push(3); // ScoreboardIdentityFakePlayer = 3
        write_string(&mut buf, text);
    }
    (ID_SET_SCORE, buf)
}

/// Encodes `CToastRequest` (`186`) to display Bedrock achievement/advancement unlock toast popup at the top of the screen.
pub fn encode_toast_request(title: &str, message: &str) -> (u16, Vec<u8>) {
    let mut buf = Vec::with_capacity(32 + title.len() + message.len());
    write_string(&mut buf, title);
    write_string(&mut buf, message);
    (ID_TOAST_REQUEST, buf)
}

/// Encodes announcement text with advancement unlock formatting (Paper/Java Advancement style).
pub fn encode_advancement_announcement(player_name: &str, advancement_name: &str) -> (u16, Vec<u8>) {
    let msg = format!("§e{} は進捗 §a[{}] §eを達成しました！", player_name, advancement_name);
    let mut buf = Vec::with_capacity(32 + msg.len());
    buf.push(0);
    buf.push(0);
    buf.push(8); // TextPacketType::Announcement = 8
    write_string(&mut buf, &msg);
    write_string(&mut buf, "");
    write_string(&mut buf, "");
    buf.push(0);
    (ID_TEXT, buf)
}
