use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::sync::{RwLock, mpsc};
use tracing::info;
use uuid::Uuid;

use crate::protocol::packets::*;
use crate::protocol::world::*;

pub type ActiveGameMode = GameWorld;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MinigameState {
    Waiting,
    Countdown(u32),
    InGame,
    Ending(u32),
}

#[derive(Debug, Clone)]
pub struct ConnectedPlayer {
    pub runtime_id: u64,
    pub uuid: Uuid,
    pub name: String,
    pub xuid: String,
    pub skin: PlayerSkin,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub pitch: f32,
    pub yaw: f32,
    pub head_yaw: f32,
    pub sneaking: bool,
    pub sprinting: bool,
    pub mode: ActiveGameMode,
    pub current_world: GameWorld,
    pub in_dimension_switch: bool,
    pub portal_cooldown_ticks: u32,
    pub parkour_checkpoint: u32,
    pub is_alive: bool,
    pub tx: mpsc::UnboundedSender<Vec<(u16, Vec<u8>)>>,
}

struct PendingDecayBlock {
    x: i32,
    y: i32,
    z: i32,
    ticks_remaining: u32,
    stage: u8, // 0 = turn to redstone warning, 1 = turn to air
}

pub struct WorldManager {
    next_runtime_id: AtomicU64,
    players: RwLock<HashMap<u64, ConnectedPlayer>>,
    custom_blocks: RwLock<HashMap<(i32, i32, i32), u32>>,
    // Minigame arena state
    decay_blocks: RwLock<Vec<PendingDecayBlock>>,
    tnt_arena_dirty: RwLock<bool>,
    spleef_arena_dirty: RwLock<bool>,
    // Game loop state machine for each minigame
    tnt_state: RwLock<MinigameState>,
    spleef_state: RwLock<MinigameState>,
    sumo_state: RwLock<MinigameState>,
}

impl Default for WorldManager {
    fn default() -> Self {
        Self::new()
    }
}

impl WorldManager {
    pub fn new() -> Self {
        let custom_map = load_custom_map("maps/custom_hub.json");
        let mut custom_blocks = HashMap::new();
        for b in custom_map.blocks {
            if let Some(id) = block_name_to_id(&b.block) {
                custom_blocks.insert((b.x, b.y, b.z), id);
            }
        }
        info!(
            "[WorldManager] Initialized with {} custom blocks from maps/custom_hub.json",
            custom_blocks.len()
        );

        Self {
            next_runtime_id: AtomicU64::new(1),
            players: RwLock::new(HashMap::new()),
            custom_blocks: RwLock::new(custom_blocks),
            decay_blocks: RwLock::new(Vec::new()),
            tnt_arena_dirty: RwLock::new(false),
            spleef_arena_dirty: RwLock::new(false),
            tnt_state: RwLock::new(MinigameState::Waiting),
            spleef_state: RwLock::new(MinigameState::Waiting),
            sumo_state: RwLock::new(MinigameState::Waiting),
        }
    }

    pub fn allocate_runtime_id(&self) -> u64 {
        self.next_runtime_id.fetch_add(1, Ordering::Relaxed)
    }

    pub async fn get_custom_blocks_snapshot(&self) -> Vec<(i32, i32, i32, u32)> {
        let map = self.custom_blocks.read().await;
        map.iter().map(|(&(x, y, z), &id)| (x, y, z, id)).collect()
    }

    /// Registers a newly spawned player, sends them all existing players + Hub NPCs + custom blocks + hotbar items,
    /// and broadcasts the new player to all existing players.
    pub async fn register_player(&self, player: ConnectedPlayer) {
        let rid = player.runtime_id;

        // 1. Give Hub hotbar items (Compass, Parkour Feather, etc.) & custom blocks
        let mut ui_batch = vec![encode_hub_inventory(), encode_player_hotbar(0)];
        {
            let cblocks = self.custom_blocks.read().await;
            for (&(x, y, z), &block_id) in cblocks.iter() {
                ui_batch.push(encode_update_block(x, y, z, block_id));
            }
        }
        ui_batch.push(encode_set_title(
            TITLE_TYPE_TITLE,
            "§b§lZELRIA",
            10,
            50,
            15,
        ));
        ui_batch.push(encode_set_title(
            TITLE_TYPE_SUBTITLE,
            "§eコンパスを使うかポータルに入ってゲーム開始！",
            10,
            50,
            15,
        ));
        let _ = player.tx.send(ui_batch);

        // 2. Spawn Hub Guide NPCs (runtime_ids 9000..=9003) in individual batches so skins don't overflow a single frame
        let npcs = [
            (
                NPC_GAME_MASTER_ID,
                Uuid::from_u128(0x9000_0000_0000_0000_0000_0000_0000_9000),
                "§e§l★ ZELRIA GAMES ★\n§b[タップしてメニューを開く]",
                0.5f32,
                65.0f32,
                -5.5f32,
                0.0f32,
                [255, 215, 0, 255],
            ),
            (
                NPC_TNTRUN_ID,
                Uuid::from_u128(0x9001_0000_0000_0000_0000_0000_0000_9001),
                "§c§l[TNT RUN]\n§7足元のブロックが消える！",
                0.5f32,
                65.0f32,
                -15.5f32,
                0.0f32,
                [255, 60, 60, 255],
            ),
            (
                NPC_SPLEEF_ID,
                Uuid::from_u128(0x9002_0000_0000_0000_0000_0000_0000_9002),
                "§b§l[SPLEEF]\n§7雪の床を崩して落とせ！",
                15.5f32,
                65.0f32,
                0.5f32,
                90.0f32,
                [80, 220, 255, 255],
            ),
            (
                NPC_SUMO_ID,
                Uuid::from_u128(0x9003_0000_0000_0000_0000_0000_0000_9003),
                "§6§l[SUMO RING]\n§7相手を場外へ突き飛ばせ！",
                -14.5f32,
                65.0f32,
                0.5f32,
                -90.0f32,
                [255, 165, 0, 255],
            ),
        ];

        for (npc_id, npc_uuid, npc_title, nx, ny, nz, nyaw, color) in npcs {
            let npc_skin = PlayerSkin::default_colored(color);
            let _ = player.tx.send(vec![
                encode_player_list_add(npc_uuid, npc_id as i64, npc_title, "", &npc_skin),
                encode_add_player(npc_uuid, npc_title, npc_id, nx, ny, nz, 0.0, nyaw, nyaw, 0),
            ]);
        }

        // 3. Synchronize with existing online players
        let mut players_guard = self.players.write().await;

        // Packets describing the new player for existing players
        let new_plist = encode_player_list_add(
            player.uuid,
            player.runtime_id as i64,
            &player.name,
            &player.xuid,
            &player.skin,
        );
        let new_add = encode_add_player(
            player.uuid,
            &player.name,
            player.runtime_id,
            player.x,
            player.y,
            player.z,
            player.pitch,
            player.yaw,
            player.head_yaw,
            0,
        );
        let join_msg = encode_system_message(&format!(
            "§b§lZELRIA§r §8>> §e{} §aさんがサーバーに参加しました！ (§b{}人§aオンライン)",
            player.name,
            players_guard.len() + 1
        ));

        for existing in players_guard.values() {
            // Send existing player to new player
            let _ = player.tx.send(vec![
                encode_player_list_add(
                    existing.uuid,
                    existing.runtime_id as i64,
                    &existing.name,
                    &existing.xuid,
                    &existing.skin,
                ),
                encode_add_player(
                    existing.uuid,
                    &existing.name,
                    existing.runtime_id,
                    existing.x,
                    existing.y,
                    existing.z,
                    existing.pitch,
                    existing.yaw,
                    existing.head_yaw,
                    0,
                ),
            ]);

            // Send new player to existing player
            let _ = existing.tx.send(vec![
                new_plist.clone(),
                new_add.clone(),
                join_msg.clone(),
            ]);
        }

        players_guard.insert(rid, player);
    }

    pub async fn unregister_player(&self, runtime_id: u64) {
        let mut players_guard = self.players.write().await;
        if let Some(removed) = players_guard.remove(&runtime_id) {
            let rm_actor = encode_remove_actor(runtime_id as i64);
            let rm_plist = encode_player_list_remove(removed.uuid);
            let leave_msg = encode_system_message(&format!(
                "§b§lZELRIA§r §8>> §7{} さんが退出しました。",
                removed.name
            ));
            for existing in players_guard.values() {
                let _ = existing.tx.send(vec![
                    rm_actor.clone(),
                    rm_plist.clone(),
                    leave_msg.clone(),
                ]);
            }
        }
    }

    pub async fn broadcast_packets(&self, packets: Vec<(u16, Vec<u8>)>, exclude_id: Option<u64>) {
        if packets.is_empty() {
            return;
        }
        let players_guard = self.players.read().await;
        for (id, p) in players_guard.iter() {
            if Some(*id) != exclude_id {
                let _ = p.tx.send(packets.clone());
            }
        }
    }

    pub async fn send_to_player(&self, runtime_id: u64, packets: Vec<(u16, Vec<u8>)>) {
        let players_guard = self.players.read().await;
        if let Some(p) = players_guard.get(&runtime_id) {
            let _ = p.tx.send(packets);
        }
    }

    /// Opens the main Zelria Minigame Selector UI (`CModalFormRequest`) for a player.
    pub async fn open_game_selector(&self, runtime_id: u64) {
        let form_pkt = encode_game_selector_form(FORM_ID_MAIN_MENU);
        self.send_to_player(runtime_id, vec![form_pkt]).await;
    }

    /// Handles a player's response from the Minigame Selector modal form.
    pub async fn handle_form_response(&self, runtime_id: u64, form_id: u32, button_idx: u32) {
        if form_id != FORM_ID_MAIN_MENU {
            return;
        }
        match button_idx {
            0 => self.start_minigame_for_player(runtime_id, ActiveGameMode::TntRun).await,
            1 => self.start_minigame_for_player(runtime_id, ActiveGameMode::Spleef).await,
            2 => self.start_minigame_for_player(runtime_id, ActiveGameMode::Sumo).await,
            3 => {
                // Teleport to Hub Parkour start
                self.teleport_player(
                    runtime_id,
                    0.5,
                    66.0,
                    11.5,
                    0.0,
                    ActiveGameMode::Hub,
                    "§a§lHUB PARKOUR",
                    "§f頂上のエメラルド台座を目指そう！",
                )
                .await;
            }
            4 => {
                // Return to Hub Spawn
                self.teleport_player(
                    runtime_id,
                    0.5,
                    66.0,
                    0.5,
                    180.0,
                    ActiveGameMode::Hub,
                    "§b§lZELRIA HUB",
                    "§7メインロビーへ戻りました",
                )
                .await;
            }
            _ => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn teleport_player(
        &self,
        runtime_id: u64,
        x: f32,
        y: f32,
        z: f32,
        yaw: f32,
        new_mode: ActiveGameMode,
        title: &str,
        subtitle: &str,
    ) {
        let (old_world, player_tx, player_name) = {
            let mut players_guard = self.players.write().await;
            if let Some(p) = players_guard.get_mut(&runtime_id) {
                let old = p.current_world;
                p.x = x;
                p.y = y + 1.62;
                p.z = z;
                p.yaw = yaw;
                p.head_yaw = yaw;
                p.mode = new_mode;
                p.current_world = new_mode;
                p.portal_cooldown_ticks = 40;
                (old, Some(p.tx.clone()), p.name.clone())
            } else {
                return;
            }
        };

        let Some(tx) = player_tx else { return };
        let world_changing = old_world != new_mode;

        if world_changing {
            info!(
                "[WorldManager] Player '{}' (id={}) switching world: {:?} -> {:?}",
                player_name, runtime_id, old_world, new_mode
            );

            // 1. Trigger cinematic portal transition:
            // Camera Fade to dark End Portal atmosphere (fade in: 0.3s, hold: 0.5s, fade out: 0.5s, black)
            // + Portal travel sound effect
            let fade_pkt = encode_camera_fade(0.3, 0.5, 0.5, 0.0, 0.0, 0.0);
            let portal_sound = encode_level_sound_event("portal.travel", x, y, z);
            let _ = tx.send(vec![fade_pkt, portal_sound]);

            // 2. Stream target world chunks (radius = 3)
            let mut world_chunks = Vec::new();
            for cx in -3..=3 {
                for cz in -3..=3 {
                    world_chunks.push(encode_world_chunk(new_mode, cx, cz));
                }
            }
            let _ = tx.send(world_chunks);

            // 3. Teleport player to destination, set spawn status & titles
            let tp_self = encode_move_player(
                runtime_id,
                x,
                y + 1.62,
                z,
                0.0,
                yaw,
                yaw,
                MOVE_MODE_TELEPORT,
                true,
            );
            let spawn_status = encode_play_status(PLAY_STATUS_PLAYER_SPAWN);
            let t_pkt = encode_set_title(TITLE_TYPE_TITLE, title, 5, 35, 10);
            let sub_pkt = encode_set_title(TITLE_TYPE_SUBTITLE, subtitle, 5, 35, 10);

            let _ = tx.send(vec![tp_self.clone(), spawn_status, t_pkt, sub_pkt]);

            // Notify other players in the new world
            let players_guard = self.players.read().await;
            for (other_id, other) in players_guard.iter() {
                if *other_id != runtime_id && other.current_world == new_mode {
                    let _ = other.tx.send(vec![tp_self.clone()]);
                }
            }
        } else {
            // Same world teleport
            let tp_self = encode_move_player(
                runtime_id,
                x,
                y + 1.62,
                z,
                0.0,
                yaw,
                yaw,
                MOVE_MODE_TELEPORT,
                true,
            );
            let t_pkt = encode_set_title(TITLE_TYPE_TITLE, title, 5, 35, 10);
            let sub_pkt = encode_set_title(TITLE_TYPE_SUBTITLE, subtitle, 5, 35, 10);
            let _ = tx.send(vec![tp_self.clone(), t_pkt, sub_pkt]);

            let players_guard = self.players.read().await;
            for (other_id, other) in players_guard.iter() {
                if *other_id != runtime_id && other.current_world == new_mode {
                    let _ = other.tx.send(vec![tp_self.clone()]);
                }
            }
        }
    }

    pub async fn start_minigame_for_player(&self, runtime_id: u64, mode: ActiveGameMode) {
        let (lobby_x, lobby_y, lobby_z, lobby_yaw) = mode.lobby_spawn();
        match mode {
            ActiveGameMode::TntRun => {
                self.reset_tnt_arena().await;
                self.teleport_player(
                    runtime_id,
                    lobby_x,
                    lobby_y,
                    lobby_z,
                    lobby_yaw,
                    ActiveGameMode::TntRun,
                    "§c§lTNT RUN",
                    "§e専用待機ロビー §7(足元からアリーナを見下ろせます)",
                )
                .await;
                let player_name = self.get_player_name(runtime_id).await;
                self.broadcast_packets(
                    vec![encode_system_message(&format!(
                        "§c§l[TNT Run] §e{} §fが TNT Run 専用ワールドに移動しました！ (§b/tntrun §7で参加)",
                        player_name
                    ))],
                    None,
                )
                .await;
            }
            ActiveGameMode::Spleef => {
                self.reset_spleef_arena().await;
                self.teleport_player(
                    runtime_id,
                    lobby_x,
                    lobby_y,
                    lobby_z,
                    lobby_yaw,
                    ActiveGameMode::Spleef,
                    "§b§lSPLEEF",
                    "§b専用アイスラウンジ §7(ダイヤモンド＆氷の展望テラス)",
                )
                .await;
                let player_name = self.get_player_name(runtime_id).await;
                self.broadcast_packets(
                    vec![encode_system_message(&format!(
                        "§b§l[Spleef] §e{} §fが Spleef 専用ワールドに移動しました！ (§b/spleef §7で参加)",
                        player_name
                    ))],
                    None,
                )
                .await;
            }
            ActiveGameMode::Sumo => {
                self.teleport_player(
                    runtime_id,
                    lobby_x,
                    lobby_y,
                    lobby_z,
                    lobby_yaw,
                    ActiveGameMode::Sumo,
                    "§6§lSUMO KNOCKBACK",
                    "§6専用コロシアム観客スタンド §7(金と赤の闘技場)",
                )
                .await;
                let player_name = self.get_player_name(runtime_id).await;
                self.broadcast_packets(
                    vec![encode_system_message(&format!(
                        "§6§l[Sumo] §e{} §fが Sumo 専用ワールドに移動しました！ (§b/sumo §7で参加)",
                        player_name
                    ))],
                    None,
                )
                .await;
            }
            ActiveGameMode::Hub => {
                self.teleport_player(
                    runtime_id,
                    lobby_x,
                    lobby_y,
                    lobby_z,
                    lobby_yaw,
                    ActiveGameMode::Hub,
                    "§b§lZELRIA HUB",
                    "§7メインロビー",
                )
                .await;
            }
        }
    }

    pub async fn get_player_name(&self, runtime_id: u64) -> String {
        let guard = self.players.read().await;
        guard
            .get(&runtime_id)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "Player".to_string())
    }

    pub async fn reset_tnt_arena(&self) {
        let mut dirty = self.tnt_arena_dirty.write().await;
        if !*dirty {
            return;
        }
        *dirty = false;
        self.decay_blocks.write().await.clear();

        let mut updates = Vec::new();
        // Layer 1 (Y=100, Radius 14)
        for x in -14i32..=14i32 {
            for z in -14i32..=14i32 {
                let d2 = x * x + z * z;
                if d2 <= 196 {
                    let block_id = if d2 >= 169 {
                        BLOCK_RED_CONCRETE
                    } else if (x + z).rem_euclid(2) == 0 {
                        BLOCK_GOLD
                    } else {
                        BLOCK_YELLOW_CONCRETE
                    };
                    updates.push(encode_update_block(x, 100, z, block_id));
                }
            }
        }
        // Layer 2 (Y=85, Radius 16)
        for x in -16i32..=16i32 {
            for z in -16i32..=16i32 {
                let d2 = x * x + z * z;
                if d2 <= 256 {
                    let block_id = if d2 >= 225 {
                        BLOCK_ORANGE_CONCRETE
                    } else if (x + z).rem_euclid(2) == 0 {
                        BLOCK_RED_CONCRETE
                    } else {
                        BLOCK_QUARTZ
                    };
                    updates.push(encode_update_block(x, 85, z, block_id));
                }
            }
        }
        // Layer 3 (Y=70, Radius 18)
        for x in -18i32..=18i32 {
            for z in -18i32..=18i32 {
                let d2 = x * x + z * z;
                if d2 <= 324 {
                    let block_id = if d2 >= 289 {
                        BLOCK_OBSIDIAN
                    } else if (x + z).rem_euclid(2) == 0 {
                        BLOCK_PURPLE_CONCRETE
                    } else {
                        BLOCK_AMETHYST
                    };
                    updates.push(encode_update_block(x, 70, z, block_id));
                }
            }
        }

        self.broadcast_packets(updates, None).await;
    }

    pub async fn reset_spleef_arena(&self) {
        let mut dirty = self.spleef_arena_dirty.write().await;
        if !*dirty {
            return;
        }
        *dirty = false;

        let mut updates = Vec::new();
        for x in -14i32..=14i32 {
            for z in -14i32..=14i32 {
                let d2 = x * x + z * z;
                if d2 <= 196 {
                    let block_id = if d2 >= 169 {
                        BLOCK_DIAMOND
                    } else if x.abs() <= 1 && z.abs() <= 1 {
                        BLOCK_SEA_LANTERN
                    } else {
                        BLOCK_SNOW
                    };
                    updates.push(encode_update_block(x, 100, z, block_id));
                }
            }
        }
        self.broadcast_packets(updates, None).await;
    }

    /// Handles player movement, block punches, item right-clicks, and portal pads.
    pub async fn handle_player_input(&self, runtime_id: u64, input: PlayerInputTick) {
        let mut move_broadcast = None;
        let mut trigger_menu = false;
        let mut trigger_portal: Option<ActiveGameMode> = None;
        let mut parkour_win = false;
        let mut eliminated_mode: Option<(ActiveGameMode, String)> = None;
        let mut feet_pos_for_tnt: Option<(f32, f32, f32)> = None;
        let player_mode;

        {
            let mut players_guard = self.players.write().await;
            let Some(p) = players_guard.get_mut(&runtime_id) else {
                return;
            };

            let dx = input.x - p.x;
            let dy = input.y - p.y;
            let dz = input.z - p.z;
            let dyaw = (input.yaw - p.yaw).abs();
            let dpitch = (input.pitch - p.pitch).abs();
            let moved = (dx * dx + dy * dy + dz * dz) > 0.0004 || dyaw > 0.5 || dpitch > 0.5;

            p.x = input.x;
            p.y = input.y;
            p.z = input.z;
            p.pitch = input.pitch;
            p.yaw = input.yaw;
            p.head_yaw = input.head_yaw;
            player_mode = p.mode;

            if moved {
                move_broadcast = Some(encode_move_player(
                    runtime_id,
                    p.x,
                    p.y,
                    p.z,
                    p.pitch,
                    p.yaw,
                    p.head_yaw,
                    MOVE_MODE_NORMAL,
                    true,
                ));
            }

            // Check if player used the hotbar Compass / item
            if input.start_using_item {
                trigger_menu = true;
            }

            let feet_y = p.y - 1.62;

            // Check Hub Portals & Parkour when in Hub
            if p.mode == ActiveGameMode::Hub && p.portal_cooldown_ticks == 0 {
                // North TNT Run Portal: around (0, 65, -18), radius 2.5
                if (p.x - 0.5).abs() < 2.2 && (p.z - (-18.0)).abs() < 2.2 && (64.5..68.0).contains(&feet_y) {
                    trigger_portal = Some(ActiveGameMode::TntRun);
                }
                // East Spleef Portal: around (18, 65, 0), radius 2.5
                else if (p.x - 18.0).abs() < 2.2 && (p.z - 0.5).abs() < 2.2 && (64.5..68.0).contains(&feet_y) {
                    trigger_portal = Some(ActiveGameMode::Spleef);
                }
                // West Sumo Portal: around (-18, 65, 0), radius 2.5
                else if (p.x - (-18.0)).abs() < 2.2 && (p.z - 0.5).abs() < 2.2 && (64.5..68.0).contains(&feet_y) {
                    trigger_portal = Some(ActiveGameMode::Sumo);
                }
                // Parkour Goal Crown at (0, 77..79, 25)
                else if (p.x - 0.5).abs() < 2.8 && (p.z - 25.0).abs() < 2.8 && feet_y >= 76.5 {
                    p.portal_cooldown_ticks = 60;
                    parkour_win = true;
                }
                // Fall into void in Hub
                else if feet_y < 45.0 {
                    trigger_portal = Some(ActiveGameMode::Hub);
                }
            }

            // Minigame active checks in each dedicated world
            match p.mode {
                ActiveGameMode::TntRun => {
                    // Check if player jumped down from the waiting lobby into the arena
                    if feet_y > 105.0 && feet_y < 124.0 {
                        // Falling from lobby to arena
                    } else if (99.0..102.5).contains(&feet_y) || (84.0..87.5).contains(&feet_y) || (69.0..72.5).contains(&feet_y) {
                        feet_pos_for_tnt = Some((p.x, feet_y, p.z));
                    } else if feet_y < 50.0 {
                        eliminated_mode = Some((ActiveGameMode::TntRun, p.name.clone()));
                    }
                }
                ActiveGameMode::Spleef => {
                    if feet_y < 85.0 {
                        eliminated_mode = Some((ActiveGameMode::Spleef, p.name.clone()));
                    }
                }
                ActiveGameMode::Sumo => {
                    if feet_y < 85.0 {
                        eliminated_mode = Some((ActiveGameMode::Sumo, p.name.clone()));
                    }
                }
                ActiveGameMode::Hub => {}
            }
        }

        if let Some(pkt) = move_broadcast {
            self.broadcast_packets(vec![pkt], Some(runtime_id)).await;
        }

        // Handle block breaking / punching in Spleef
        if !input.punched_blocks.is_empty() && player_mode == ActiveGameMode::Spleef {
            let mut updates = Vec::new();
            for (bx, by, bz) in input.punched_blocks {
                if by == 100 && (bx * bx + bz * bz) <= 169 {
                    updates.push(encode_update_block(bx, by, bz, BLOCK_AIR));
                }
            }
            if !updates.is_empty() {
                *self.spleef_arena_dirty.write().await = true;
                self.broadcast_packets(updates, None).await;
            }
        }

        // Schedule TNT Run block decay under player's feet across all 3 layers (Y=100, Y=85, Y=70)
        if let Some((fx, fy, fz)) = feet_pos_for_tnt {
            let (target_y, max_r2) = if (99.0..102.5).contains(&fy) {
                (100, 196) // Layer 1
            } else if (84.0..87.5).contains(&fy) {
                (85, 256) // Layer 2
            } else {
                (70, 324) // Layer 3
            };

            let offsets = [(0.0f32, 0.0f32), (0.22, 0.22), (-0.22, 0.22), (0.22, -0.22), (-0.22, -0.22)];
            let mut decay_guard = self.decay_blocks.write().await;
            let mut dirty_guard = self.tnt_arena_dirty.write().await;
            for (ox, oz) in offsets {
                let bx = (fx + ox).floor() as i32;
                let bz = (fz + oz).floor() as i32;
                if (bx * bx + bz * bz) < max_r2 {
                    let already = decay_guard.iter().any(|b| b.x == bx && b.y == target_y && b.z == bz);
                    if !already {
                        *dirty_guard = true;
                        decay_guard.push(PendingDecayBlock {
                            x: bx,
                            y: target_y,
                            z: bz,
                            ticks_remaining: 2, // 200ms until warning redstone
                            stage: 0,
                        });
                    }
                }
            }
        }

        if trigger_menu {
            self.open_game_selector(runtime_id).await;
        }

        if let Some(target_mode) = trigger_portal {
            self.start_minigame_for_player(runtime_id, target_mode).await;
        }

        if parkour_win {
            let name = self.get_player_name(runtime_id).await;
            let msg = encode_system_message(&format!(
                "§a§l[PARKOUR] §e§l{} §aがロビーアスレチックの頂上に到達しました！🎉",
                name
            ));
            let t1 = encode_set_title(TITLE_TYPE_TITLE, "§a§lCONGRATULATIONS!", 5, 40, 10);
            let t2 = encode_set_title(
                TITLE_TYPE_SUBTITLE,
                "§eロビーアスレチック制覇！おめでとう！",
                5,
                40,
                10,
            );
            self.send_to_player(runtime_id, vec![t1, t2]).await;
            self.broadcast_packets(vec![msg], None).await;
        }

        if let Some((mode, name)) = eliminated_mode {
            let game_label = match mode {
                ActiveGameMode::TntRun => "TNT Run",
                ActiveGameMode::Spleef => "Spleef",
                ActiveGameMode::Sumo => "Sumo",
                ActiveGameMode::Hub => "Hub",
            };
            {
                let mut guard = self.players.write().await;
                if let Some(p) = guard.get_mut(&runtime_id) {
                    p.is_alive = false;
                }
            }
            self.teleport_player(
                runtime_id,
                0.5,
                66.0,
                0.5,
                180.0,
                ActiveGameMode::Hub,
                "§c§lGAME OVER!",
                &format!("§7{} から落下しました！ロビーへ戻ります", game_label),
            )
            .await;
            self.broadcast_packets(
                vec![encode_system_message(&format!(
                    "§e§l[{}] §c{} §7がアリーナから脱落しました！",
                    game_label, name
                ))],
                None,
            )
            .await;

            // Check if any players remain in that arena; if not, reset the arena floor!
            let any_left = {
                let guard = self.players.read().await;
                guard.values().any(|p| p.mode == mode)
            };
            if !any_left {
                match mode {
                    ActiveGameMode::TntRun => self.reset_tnt_arena().await,
                    ActiveGameMode::Spleef => self.reset_spleef_arena().await,
                    _ => {}
                }
            }
        }
    }

    /// Handles entity interaction or attack (e.g. tapping a Hub NPC or hitting a player in Sumo).
    pub async fn handle_entity_interaction(&self, attacker_id: u64, target_id: u64, is_attack: bool) {
        // Check if target is one of our Hub NPCs
        match target_id {
            NPC_GAME_MASTER_ID => {
                self.open_game_selector(attacker_id).await;
                return;
            }
            NPC_TNTRUN_ID => {
                self.start_minigame_for_player(attacker_id, ActiveGameMode::TntRun)
                    .await;
                return;
            }
            NPC_SPLEEF_ID => {
                self.start_minigame_for_player(attacker_id, ActiveGameMode::Spleef)
                    .await;
                return;
            }
            NPC_SUMO_ID => {
                self.start_minigame_for_player(attacker_id, ActiveGameMode::Sumo)
                    .await;
                return;
            }
            _ => {}
        }

        // PvP Knockback in Sumo (or Spleef/Hub duels)
        if is_attack {
            let mut kb_packets = Vec::new();
            let mut target_tx = None;
            {
                let guard = self.players.read().await;
                if let (Some(attacker), Some(victim)) =
                    (guard.get(&attacker_id), guard.get(&target_id))
                {
                    let dx = victim.x - attacker.x;
                    let dz = victim.z - attacker.z;
                    let dist = (dx * dx + dz * dz).sqrt().max(0.1);
                    let strength = if victim.mode == ActiveGameMode::Sumo {
                        0.95
                    } else {
                        0.55
                    };
                    let vx = (dx / dist) * strength;
                    let vz = (dz / dist) * strength;
                    let vy = 0.42;

                    kb_packets.push(encode_set_actor_motion(target_id, vx, vy, vz));
                    target_tx = Some(victim.tx.clone());
                }
            }
            if let Some(tx) = target_tx {
                let _ = tx.send(kb_packets);
            }
        }
    }

    /// Handles chat messages and in-game commands (`/menu`, `/tntrun`, `/spleef`, `/sumo`, `/hub`, `/setblock`, `/savehub`).
    pub async fn handle_chat_or_command(&self, runtime_id: u64, message: &str) {
        let trimmed = message.trim();
        let player_name = self.get_player_name(runtime_id).await;

        if let Some(cmd_line) = trimmed.strip_prefix('/') {
            let mut parts = cmd_line.split_whitespace();
            let cmd = parts.next().unwrap_or("").to_ascii_lowercase();
            match cmd.as_str() {
                "menu" | "game" | "games" | "gui" => {
                    self.open_game_selector(runtime_id).await;
                }
                "tntrun" | "tnt" => {
                    self.start_minigame_for_player(runtime_id, ActiveGameMode::TntRun)
                        .await;
                }
                "spleef" => {
                    self.start_minigame_for_player(runtime_id, ActiveGameMode::Spleef)
                        .await;
                }
                "sumo" => {
                    self.start_minigame_for_player(runtime_id, ActiveGameMode::Sumo)
                        .await;
                }
                "hub" | "lobby" | "spawn" => {
                    self.start_minigame_for_player(runtime_id, ActiveGameMode::Hub)
                        .await;
                }
                "parkour" => {
                    self.teleport_player(
                        runtime_id,
                        0.5,
                        66.0,
                        11.5,
                        0.0,
                        ActiveGameMode::Hub,
                        "§a§lHUB PARKOUR",
                        "§f頂上のエメラルド台座を目指そう！",
                    )
                    .await;
                }
                "setblock" => {
                    // /setblock <x> <y> <z> <block_name>
                    let (Some(xs), Some(ys), Some(zs), Some(bname)) =
                        (parts.next(), parts.next(), parts.next(), parts.next())
                    else {
                        self.send_to_player(
                            runtime_id,
                            vec![encode_system_message(
                                "§c使い方: /setblock <x> <y> <z> <quartz|gold|diamond|emerald|sea_lantern|glowstone|obsidian|snow|ice|red|cyan|purple|air>",
                            )],
                        )
                        .await;
                        return;
                    };
                    let (Ok(x), Ok(y), Ok(z)) =
                        (xs.parse::<i32>(), ys.parse::<i32>(), zs.parse::<i32>())
                    else {
                        return;
                    };
                    let Some(block_id) = block_name_to_id(bname) else {
                        self.send_to_player(
                            runtime_id,
                            vec![encode_system_message(&format!(
                                "§c不明なブロック名です: {}",
                                bname
                            ))],
                        )
                        .await;
                        return;
                    };
                    {
                        let mut cblocks = self.custom_blocks.write().await;
                        cblocks.insert((x, y, z), block_id);
                    }
                    self.broadcast_packets(vec![encode_update_block(x, y, z, block_id)], None)
                        .await;
                    self.send_to_player(
                        runtime_id,
                        vec![encode_system_message(&format!(
                            "§a[Builder] ({}, {}, {}) に {} を設置しました！ (/savehub で保存)",
                            x, y, z, bname
                        ))],
                    )
                    .await;
                }
                "savehub" => {
                    let cblocks = self.custom_blocks.read().await;
                    let count = save_custom_map("maps/custom_hub.json", &cblocks);
                    self.send_to_player(
                        runtime_id,
                        vec![encode_system_message(&format!(
                            "§a[Builder] カスタムマップ (maps/custom_hub.json) に {} 個のブロックを保存しました！",
                            count
                        ))],
                    )
                    .await;
                }
                "help" => {
                    self.send_to_player(
                        runtime_id,
                        vec![encode_system_message(
                            "§b§l=== ZELRIA COMMANDS ===\n§e/menu §7- ミニゲーム選択UIを開く\n§e/tntrun §7- TNT Run を開始\n§e/spleef §7- Spleef を開始\n§e/sumo §7- Sumo を開始\n§e/parkour §7- アスレチックへ移動\n§e/hub §7- ロビーへ戻る\n§e/setblock <x> <y> <z> <block> §7- ブロック設置\n§e/savehub §7- カスタム建築を保存",
                        )],
                    )
                    .await;
                }
                _ => {
                    self.send_to_player(
                        runtime_id,
                        vec![encode_system_message(
                            "§c不明なコマンドです。§e/help §cまたは §e/menu §cを入力してください。",
                        )],
                    )
                    .await;
                }
            }
            return;
        }

        info!("[Chat] <{}> {}", player_name, trimmed);
        let chat_pkt = encode_system_message(&format!("§b[Zelria] §e{} §8>> §f{}", player_name, trimmed));
        self.broadcast_packets(vec![chat_pkt], None).await;
    }

    /// Runs at 10Hz (every 100ms) to process TNT Run block decay, Minigame State Machines, and cooldowns.
    pub async fn tick_10hz(&self) {
        // 1. Cooldowns
        {
            let mut players_guard = self.players.write().await;
            for p in players_guard.values_mut() {
                if p.portal_cooldown_ticks > 0 {
                    p.portal_cooldown_ticks -= 1;
                }
            }
        }

        // 2. Process TNT Run decaying blocks
        let mut block_updates = Vec::new();
        {
            let mut decay_guard = self.decay_blocks.write().await;
            let mut i = 0;
            while i < decay_guard.len() {
                if decay_guard[i].ticks_remaining > 0 {
                    decay_guard[i].ticks_remaining -= 1;
                    i += 1;
                } else if decay_guard[i].stage == 0 {
                    // Stage 0 -> turn block to glowing Redstone warning for 300ms (3 ticks)
                    let b = &mut decay_guard[i];
                    block_updates.push(encode_update_block(b.x, b.y, b.z, BLOCK_REDSTONE));
                    b.stage = 1;
                    b.ticks_remaining = 3;
                    i += 1;
                } else {
                    // Stage 1 -> turn block to Air!
                    let b = decay_guard.swap_remove(i);
                    block_updates.push(encode_update_block(b.x, b.y, b.z, BLOCK_AIR));
                }
            }
        }

        if !block_updates.is_empty() {
            self.broadcast_packets(block_updates, None).await;
        }

        // 3. Process Minigame State Machines (TNT Run, Spleef, Sumo)
        self.tick_minigame_state(ActiveGameMode::TntRun).await;
        self.tick_minigame_state(ActiveGameMode::Spleef).await;
        self.tick_minigame_state(ActiveGameMode::Sumo).await;
    }

    /// Progresses countdowns, starts matches, and handles endings for each minigame world.
    async fn tick_minigame_state(&self, game: ActiveGameMode) {
        let (state_ref, arena_name) = match game {
            ActiveGameMode::TntRun => (&self.tnt_state, "TNT Run"),
            ActiveGameMode::Spleef => (&self.spleef_state, "Spleef"),
            ActiveGameMode::Sumo => (&self.sumo_state, "Sumo"),
            ActiveGameMode::Hub => return,
        };

        let mut state = state_ref.write().await;
        let players_in_world: Vec<(u64, String, bool)> = {
            let guard = self.players.read().await;
            guard
                .values()
                .filter(|p| p.current_world == game)
                .map(|p| (p.runtime_id, p.name.clone(), p.is_alive))
                .collect()
        };

        let total_players = players_in_world.len();
        let alive_players: Vec<&(u64, String, bool)> =
            players_in_world.iter().filter(|p| p.2).collect();

        match *state {
            MinigameState::Waiting => {
                if total_players >= 1 {
                    // Start countdown: 100 ticks = 10 seconds
                    *state = MinigameState::Countdown(100);
                    let msg = encode_system_message(&format!(
                        "§b§l[{}] §eプレイヤーが参加しました！ §a10秒後に試合が始まります！",
                        arena_name
                    ));
                    self.broadcast_to_world(game, vec![msg]).await;
                }
            }
            MinigameState::Countdown(ref mut ticks) => {
                if total_players == 0 {
                    *state = MinigameState::Waiting;
                    return;
                }
                *ticks = ticks.saturating_sub(1);
                let t = *ticks;
                // Announce at 5s, 3s, 2s, 1s
                if t == 50 || t == 30 || t == 20 || t == 10 {
                    let sec = t / 10;
                    let title = encode_set_title(
                        TITLE_TYPE_TITLE,
                        &format!("§e§l{}", sec),
                        2,
                        16,
                        2,
                    );
                    let sound = encode_level_sound_event("note.pling", 0.0, 100.0, 0.0);
                    self.broadcast_to_world(game, vec![title, sound]).await;
                } else if t == 0 {
                    // Start the game!
                    *state = MinigameState::InGame;
                    let (ax, ay, az, ayaw) = game.arena_spawn();

                    // Teleport all participants to the arena surface and mark alive
                    {
                        let mut guard = self.players.write().await;
                        for p in guard.values_mut() {
                            if p.current_world == game {
                                p.is_alive = true;
                                p.x = ax;
                                p.y = ay + 1.62;
                                p.z = az;
                            }
                        }
                    }

                    for (pid, _, _) in players_in_world {
                        let tp = encode_move_player(
                            pid,
                            ax,
                            ay + 1.62,
                            az,
                            0.0,
                            ayaw,
                            ayaw,
                            MOVE_MODE_TELEPORT,
                            true,
                        );
                        let title = encode_set_title(TITLE_TYPE_TITLE, "§a§lSTART!", 5, 30, 10);
                        let sub = encode_set_title(
                            TITLE_TYPE_SUBTITLE,
                            "§f生き残りをかけて戦え！",
                            5,
                            30,
                            10,
                        );
                        let sound = encode_level_sound_event("random.levelup", ax, ay, az);
                        self.send_to_player(pid, vec![tp, title, sub, sound]).await;
                    }
                }
            }
            MinigameState::InGame => {
                if total_players == 0 {
                    *state = MinigameState::Waiting;
                    return;
                }
                // Check win condition
                if total_players >= 2 && alive_players.len() <= 1 {
                    let winner_name = alive_players
                        .first()
                        .map(|p| p.1.as_str())
                        .unwrap_or("なし");
                    let win_title = encode_set_title(
                        TITLE_TYPE_TITLE,
                        &format!("§6§lVICTORY!"),
                        5,
                        50,
                        15,
                    );
                    let win_sub = encode_set_title(
                        TITLE_TYPE_SUBTITLE,
                        &format!("§e勝者: §b{}", winner_name),
                        5,
                        50,
                        15,
                    );
                    let win_msg = encode_system_message(&format!(
                        "§6§l★ [{}] ゲーム終了！ 勝者: §e{} §6🎉",
                        arena_name, winner_name
                    ));
                    self.broadcast_to_world(game, vec![win_title, win_sub, win_msg])
                        .await;
                    *state = MinigameState::Ending(50); // 5 seconds ending screen
                }
            }
            MinigameState::Ending(ref mut ticks) => {
                *ticks = ticks.saturating_sub(1);
                if *ticks == 0 {
                    *state = MinigameState::Waiting;
                    // Reset arena blocks
                    match game {
                        ActiveGameMode::TntRun => self.reset_tnt_arena().await,
                        ActiveGameMode::Spleef => self.reset_spleef_arena().await,
                        _ => {}
                    }
                    // Teleport all remaining players back to the waiting lobby
                    let (lx, ly, lz, lyaw) = game.lobby_spawn();
                    let pids: Vec<u64> = self
                        .players
                        .read()
                        .await
                        .values()
                        .filter(|p| p.current_world == game)
                        .map(|p| p.runtime_id)
                        .collect();
                    for pid in pids {
                        self.teleport_player(
                            pid,
                            lx,
                            ly,
                            lz,
                            lyaw,
                            game,
                            "§b待機ロビー",
                            "§7次の試合をお待ちください",
                        )
                        .await;
                    }
                }
            }
        }
    }

    /// Broadcasts packets strictly to players in a specific world.
    pub async fn broadcast_to_world(&self, world: GameWorld, packets: Vec<(u16, Vec<u8>)>) {
        if packets.is_empty() {
            return;
        }
        let players_guard = self.players.read().await;
        for p in players_guard.values() {
            if p.current_world == world {
                let _ = p.tx.send(packets.clone());
            }
        }
    }
}

pub fn spawn_game_loop(world_mgr: Arc<WorldManager>) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_millis(100));
        loop {
            interval.tick().await;
            world_mgr.tick_10hz().await;
        }
    });
}
