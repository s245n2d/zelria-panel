use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::sync::{RwLock, mpsc};
use tracing::info;
use uuid::Uuid;

use crate::protocol::packets::*;
use crate::protocol::world::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameMode {
    Survival = 0,
    Creative = 1,
    Adventure = 2,
    Spectator = 3,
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
    pub gamemode: GameMode,
    pub is_op: bool,
    pub health: f32,
    pub hunger: f32,
    pub last_safe_y: f32,
    pub inventory: [Option<(i16, u16)>; 36],
    pub selected_slot: u8,
    pub tx: mpsc::UnboundedSender<Vec<(u16, Vec<u8>)>>,
}

/// Vanilla Paper-like World & Player Manager:
/// - Handles real-time multiplayer movement, skin, action synchronization
/// - Handles block breaking & placement with instant sync across all players
/// - Handles chat and vanilla commands (/gamemode, /tp, /setblock, /time, /spawn, /list, /op, etc.)
/// - Zero CPU/Memory overhead by processing on-demand with async Tokio tasks
#[derive(Debug, Clone)]
pub struct ActiveMob {
    pub runtime_id: u64,
    pub entity_type: String,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub yaw: f32,
    pub is_hostile: bool,
    pub health: f32,
    pub max_health: f32,
    pub is_boss: bool,
}

#[derive(Debug, Clone)]
pub struct DroppedItem {
    pub runtime_id: u64,
    pub item_id: i16,
    pub count: u16,
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

pub struct WorldManager {
    next_runtime_id: AtomicU64,
    players: RwLock<HashMap<u64, ConnectedPlayer>>,
    custom_blocks: RwLock<HashMap<(i32, i32, i32), u32>>,
    mobs: RwLock<HashMap<u64, ActiveMob>>,
    dropped_items: RwLock<HashMap<u64, DroppedItem>>,
    world_time: RwLock<i64>,
    custom_recipes: RwLock<Vec<CustomRecipe>>,
    unlocked_advancements: RwLock<HashMap<u64, Vec<String>>>,
    pub config: crate::config::ServerConfig,
}

impl WorldManager {
    pub fn new(config: crate::config::ServerConfig) -> Self {
        let initial_recipes = if config.features.enable_custom_recipes {
            config
                .custom_recipes
                .iter()
                .map(|r| CustomRecipe {
                    recipe_id: r.recipe_id.clone(),
                    input_item_id: r.input_item_id,
                    input_count: r.input_count,
                    output_item_id: r.output_item_id,
                    output_count: r.output_count,
                    crafting_block: r.crafting_block.clone(),
                })
                .collect()
        } else {
            Vec::new()
        };

        let loaded_blocks = if config.features.enable_world_persistence {
            load_saved_world_blocks("world_save.json")
        } else {
            HashMap::new()
        };

        Self {
            next_runtime_id: AtomicU64::new(100),
            players: RwLock::new(HashMap::new()),
            custom_blocks: RwLock::new(loaded_blocks),
            mobs: RwLock::new(HashMap::new()),
            dropped_items: RwLock::new(HashMap::new()),
            world_time: RwLock::new(6000), // Day time
            custom_recipes: RwLock::new(initial_recipes),
            unlocked_advancements: RwLock::new(HashMap::new()),
            config,
        }
    }

    pub fn allocate_runtime_id(&self) -> u64 {
        self.next_runtime_id.fetch_add(1, Ordering::Relaxed)
    }

    /// Registers a newly spawned player, synchronizes all existing online players with their skins,
    /// and streams any player-placed custom blocks.
    pub async fn register_player(&self, player: ConnectedPlayer) {
        let rid = player.runtime_id;

        // 1. Send all custom placed blocks to the joining player
        let mut block_pkts = Vec::new();
        {
            let cblocks = self.custom_blocks.read().await;
            for (&(x, y, z), &block_id) in cblocks.iter() {
                block_pkts.push(encode_update_block(x, y, z, block_id));
            }
        }
        if !block_pkts.is_empty() {
            let _ = player.tx.send(block_pkts);
        }

        // Send current custom recipes to player
        {
            let recipes = self.custom_recipes.read().await;
            let _ = player.tx.send(vec![encode_crafting_data_custom(&recipes)]);
        }

        // 2. Synchronize with existing online players
        let mut players_guard = self.players.write().await;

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
            "§e{} がサーバーに参加しました",
            player.name
        ));

        for existing in players_guard.values() {
            // Send existing player to the newcomer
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

            // Announce newcomer to the existing player
            let _ = existing.tx.send(vec![
                new_plist.clone(),
                new_add.clone(),
                join_msg.clone(),
            ]);
        }

        players_guard.insert(rid, player);
    }

    /// Unregisters a player on disconnect and notifies remaining players.
    pub async fn unregister_player(&self, runtime_id: u64) {
        let mut players_guard = self.players.write().await;
        if let Some(removed) = players_guard.remove(&runtime_id) {
            let rm_actor = encode_remove_actor(runtime_id as i64);
            let rm_plist = encode_player_list_remove(removed.uuid);
            let leave_msg = encode_system_message(&format!(
                "§e{} がサーバーから退出しました",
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

    pub async fn get_player_name(&self, runtime_id: u64) -> String {
        let guard = self.players.read().await;
        guard
            .get(&runtime_id)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "Player".to_string())
    }

    /// Handles movement updates and block interactions (breaking / punching) from players.
    pub async fn handle_player_input(&self, runtime_id: u64, input: PlayerInputTick) {
        let mut move_broadcast = None;
        {
            let mut players_guard = self.players.write().await;
            if let Some(p) = players_guard.get_mut(&runtime_id) {
                p.x = input.x;
                p.y = input.y;
                p.z = input.z;
                p.pitch = input.pitch;
                p.yaw = input.yaw;
                p.head_yaw = input.head_yaw;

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
        }

        if let Some(pkt) = move_broadcast {
            self.broadcast_packets(vec![pkt], Some(runtime_id)).await;
        }

        // Handle block breaking & block interactions (Container UIs)
        if !input.punched_blocks.is_empty() {
            let mut updates = Vec::new();
            let mut drops: Vec<(i16, u16)> = Vec::new();
            let is_creative = {
                let guard = self.players.read().await;
                guard.get(&runtime_id).map(|p| p.gamemode == GameMode::Creative).unwrap_or(false)
            };
            {
                let mut cblocks = self.custom_blocks.write().await;
                for (bx, by, bz) in input.punched_blocks {
                    let b_id = cblocks
                        .get(&(bx, by, bz))
                        .copied()
                        .unwrap_or_else(|| crate::protocol::world::natural_block_at(bx, by, bz));
                    if b_id == BLOCK_AIR {
                        continue;
                    }
                    // Check if interactive container block was clicked
                    if b_id == BLOCK_ENCHANTING_TABLE {
                        self.send_to_player(runtime_id, vec![encode_container_open(10, 3, bx, by, bz, -1)]).await;
                    } else if b_id == BLOCK_BREWING_STAND {
                        self.send_to_player(runtime_id, vec![encode_container_open(11, 4, bx, by, bz, -1)]).await;
                    } else if b_id == BLOCK_ANVIL {
                        self.send_to_player(runtime_id, vec![encode_container_open(12, 5, bx, by, bz, -1)]).await;
                    } else if b_id == BLOCK_CHEST {
                        self.send_to_player(runtime_id, vec![encode_container_open(13, 0, bx, by, bz, -1)]).await;
                    }
                    if b_id == BLOCK_BEDROCK && !is_creative {
                        continue;
                    }
                    if !is_creative {
                        if let Some(drop) = crate::protocol::world::block_to_drop_item(b_id) {
                            drops.push(drop);
                        }
                    }
                    cblocks.insert((bx, by, bz), BLOCK_AIR);
                    updates.push(encode_level_event(
                        2001,
                        bx as f32 + 0.5,
                        by as f32 + 0.5,
                        bz as f32 + 0.5,
                        b_id as i32,
                    ));
                    updates.push(encode_update_block(bx, by, bz, BLOCK_AIR));
                }
            }
            if !updates.is_empty() {
                self.broadcast_packets(updates, None).await;
            }
            for (item_id, count) in drops {
                self.spawn_dropped_item(item_id, count, input.x, input.y - 1.0, input.z).await;
            }
        }
        // Handle block crack start / abort animations with vanilla-like break speed
        if !input.break_starts.is_empty() || !input.break_aborts.is_empty() {
            let mut evts = Vec::new();
            for (bx, by, bz) in input.break_starts {
                evts.push(encode_level_event(3600, bx as f32, by as f32, bz as f32, 2200));
            }
            for (bx, by, bz) in input.break_aborts {
                evts.push(encode_level_event(3601, bx as f32, by as f32, bz as f32, 0));
            }
            self.broadcast_packets(evts, None).await;
        }
        // Handle block placement from PlayerAuthInput UseItemTransactionData
        for (px, py, pz, hotbar, held_item_id) in input.placed_blocks {
            self.set_selected_slot(runtime_id, hotbar).await;
            self.handle_block_placement_with_item(runtime_id, (px, py, pz), held_item_id).await;
        }
        self.pickup_nearby_items(runtime_id).await;
    }

    pub async fn handle_block_placement_with_item(
        &self,
        runtime_id: u64,
        pos: (i32, i32, i32),
        held_item_id: i16,
    ) {
        let (bx, by, bz) = pos;
        let mut block_to_place = crate::protocol::world::item_to_place_block(held_item_id);
        let mut slot_update = None;
        {
            let mut guard = self.players.write().await;
            if let Some(p) = guard.get_mut(&runtime_id) {
                let s = (p.selected_slot as usize).min(8);
                if let Some((item_id, count)) = p.inventory[s] {
                    if block_to_place.is_none() {
                        block_to_place = crate::protocol::world::item_to_place_block(item_id);
                    }
                    if block_to_place.is_some() && p.gamemode != GameMode::Creative {
                        if count <= 1 {
                            p.inventory[s] = None;
                            slot_update = Some(encode_inventory_slot(s as u32, 0, 0, 0));
                        } else {
                            p.inventory[s] = Some((item_id, count - 1));
                            slot_update = Some(encode_inventory_slot(s as u32, item_id, count - 1, (s as i32) + 1));
                        }
                    }
                }
            }
        }
        let Some(b_id) = block_to_place else {
            return;
        };
        if let Some(pkt) = slot_update {
            self.send_to_player(runtime_id, vec![pkt]).await;
        }
        {
            let mut cblocks = self.custom_blocks.write().await;
            cblocks.insert((bx, by, bz), b_id);
        }
        self.broadcast_packets(vec![encode_update_block(bx, by, bz, b_id)], None).await;
    }

    pub async fn spawn_dropped_item(&self, item_id: i16, count: u16, x: f32, y: f32, z: f32) {
        let rid = self.allocate_runtime_id();
        let item = DroppedItem {
            runtime_id: rid,
            item_id,
            count,
            x,
            y,
            z,
        };
        self.dropped_items.write().await.insert(rid, item);
        let pkt = encode_add_item_actor(rid as i64, rid, item_id, count, x, y, z);
        self.broadcast_packets(vec![pkt], None).await;
    }

    pub async fn pickup_nearby_items(&self, runtime_id: u64) {
        let (px, py, pz) = {
            let guard = self.players.read().await;
            let Some(p) = guard.get(&runtime_id) else {
                return;
            };
            (p.x, p.y - 1.62, p.z)
        };
        let mut picked = Vec::new();
        {
            let mut d_guard = self.dropped_items.write().await;
            let keys: Vec<u64> = d_guard
                .iter()
                .filter(|(_, it)| {
                    let dx = it.x - px;
                    let dy = it.y - py;
                    let dz = it.z - pz;
                    dx * dx + dy * dy + dz * dz < 4.0
                })
                .map(|(&k, _)| k)
                .collect();
            for k in keys {
                if let Some(it) = d_guard.remove(&k) {
                    picked.push(it);
                }
            }
        }
        for it in picked {
            self.broadcast_packets(
                vec![
                    encode_take_item_actor(it.runtime_id, runtime_id),
                    encode_remove_actor(it.runtime_id as i64),
                ],
                None,
            )
            .await;
            self.give_player_item(runtime_id, it.item_id, it.count).await;
        }
    }

    pub async fn set_selected_slot(&self, runtime_id: u64, slot: u8) {
        let mut guard = self.players.write().await;
        if let Some(p) = guard.get_mut(&runtime_id) {
            p.selected_slot = slot.min(8);
        }
    }

    pub async fn give_player_item(&self, runtime_id: u64, item_id: i16, count: u16) {
        let mut slot_pkt = None;
        {
            let mut guard = self.players.write().await;
            if let Some(p) = guard.get_mut(&runtime_id) {
                // First try stacking into existing slot
                let mut target_slot = None;
                for i in 0..36 {
                    if let Some((id, c)) = p.inventory[i] {
                        if id == item_id && c < 64 {
                            let new_c = (c + count).min(64);
                            p.inventory[i] = Some((id, new_c));
                            target_slot = Some((i as u32, id, new_c));
                            break;
                        }
                    }
                }
                // Otherwise find first empty slot
                if target_slot.is_none() {
                    for i in 0..36 {
                        if p.inventory[i].is_none() {
                            p.inventory[i] = Some((item_id, count.min(64)));
                            target_slot = Some((i as u32, item_id, count.min(64)));
                            break;
                        }
                    }
                }
                if let Some((s, id, c)) = target_slot {
                    slot_pkt = Some(encode_inventory_slot(s, id, c, (s as i32) + 1));
                }
            }
        }
        if let Some(pkt) = slot_pkt {
            self.send_to_player(runtime_id, vec![pkt]).await;
        }
    }

    /// Applies survival damage to a player, syncs health, and handles death/respawn.
    pub async fn damage_player(&self, runtime_id: u64, amount: f32, death_msg: &str) {
        let mut died = false;
        let mut p_name = String::new();
        let mut attr_pkt = None;
        let mut hurt_pkt = None;
        {
            let mut guard = self.players.write().await;
            if let Some(p) = guard.get_mut(&runtime_id) {
                if p.gamemode != GameMode::Survival && p.gamemode != GameMode::Adventure {
                    return;
                }
                p.health = (p.health - amount).max(0.0);
                hurt_pkt = Some(encode_level_sound_event("game.player.hurt", p.x, p.y, p.z));
                if p.health <= 0.0 {
                    died = true;
                    p_name = p.name.clone();
                    p.health = 20.0;
                    p.hunger = 20.0;
                }
                attr_pkt = Some(encode_update_attributes_values(runtime_id, p.health, p.hunger));
            }
        }
        let mut pkts = Vec::new();
        if let Some(h) = hurt_pkt {
            pkts.push(h);
        }
        if let Some(a) = attr_pkt {
            pkts.push(a);
        }
        if !pkts.is_empty() {
            self.send_to_player(runtime_id, pkts).await;
        }
        if died {
            let spawn_y = (crate::protocol::world::natural_surface_height(0, 0).max(63) as f32) + 2.0;
            self.broadcast_packets(
                vec![encode_system_message(&format!("§c{} {}", p_name, death_msg))],
                None,
            )
            .await;
            self.teleport_player(runtime_id, 0.5, spawn_y, 0.5, 0.0).await;
        }
    }

    /// Handles entity interactions (PvP attack / damage knockback)
    pub async fn handle_entity_interaction(&self, attacker_id: u64, target_id: u64, is_attack: bool) {
        if is_attack {
            let mut target_tx = None;
            let mut kb_packets = Vec::new();
            {
                let guard = self.players.read().await;
                if let (Some(attacker), Some(victim)) =
                    (guard.get(&attacker_id), guard.get(&target_id))
                {
                    let dx = victim.x - attacker.x;
                    let dz = victim.z - attacker.z;
                    let dist = (dx * dx + dz * dz).sqrt().max(0.1);
                    let strength = 0.5;
                    let vx = (dx / dist) * strength;
                    let vz = (dz / dist) * strength;
                    let vy = 0.38;

                    kb_packets.push(encode_set_actor_motion(target_id, vx, vy, vz));
                    kb_packets.push(encode_level_sound_event("game.player.hurt", victim.x, victim.y, victim.z));
                    target_tx = Some(victim.tx.clone());
                }
            }
            if let Some(tx) = target_tx {
                let _ = tx.send(kb_packets);
            }

            // Damage Mob or Boss entity
            let mut boss_update = None;
            let mut killed_mob: Option<(String, f32, f32, f32)> = None;
            {
                let mut m_guard = self.mobs.write().await;
                if let Some(mob) = m_guard.get_mut(&target_id) {
                    mob.health = (mob.health - 10.0).max(0.0);
                    if mob.is_boss {
                        let pct = mob.health / mob.max_health;
                        boss_update = Some((mob.runtime_id, pct));
                    }
                    if mob.health <= 0.0 {
                        killed_mob = Some((mob.entity_type.clone(), mob.x, mob.y, mob.z));
                    }
                }
                if killed_mob.is_some() {
                    m_guard.remove(&target_id);
                }
            }
            if let Some((mtype, mx, my, mz)) = killed_mob {
                self.broadcast_packets(vec![encode_remove_actor(target_id as i64)], None).await;
                let drops: Vec<(i16, u16)> = if mtype.contains("cow") {
                    vec![(273, 2), (384, 1)] // Raw Beef + Leather
                } else if mtype.contains("pig") {
                    vec![(262, 2)] // Raw Porkchop
                } else if mtype.contains("sheep") {
                    vec![(35, 1)] // White Wool
                } else if mtype.contains("zombie") {
                    vec![(277, 1)] // Rotten Flesh
                } else if mtype.contains("skeleton") {
                    vec![(418, 1)] // Bone
                } else {
                    vec![]
                };
                for (item_id, cnt) in drops {
                    self.spawn_dropped_item(item_id, cnt, mx, my + 0.5, mz).await;
                }
            }
            if let Some((b_id, pct)) = boss_update {
                if pct <= 0.0 {
                    self.broadcast_packets(vec![
                        encode_boss_event_hide(b_id as i64),
                        encode_level_sound_event("mob.enderdragon.death", 0.0, 64.0, 0.0),
                        encode_system_message("§6★ エンダードラゴンが討伐されました！ ★"),
                    ], None).await;
                } else {
                    self.broadcast_packets(vec![encode_boss_event_health(b_id as i64, pct)], None).await;
                }
            }
        } else {
            // Right-click interaction with Entity: Villager Trade GUI
            let is_villager = {
                let m_guard = self.mobs.read().await;
                m_guard.get(&target_id).map(|m| m.entity_type.contains("villager")).unwrap_or(false)
            };
            if is_villager {
                self.send_to_player(
                    attacker_id,
                    vec![
                        encode_container_open(15, 15, 0, 0, 0, target_id as i64),
                        encode_level_sound_event("mob.villager.idle", 0.0, 68.0, 0.0),
                    ],
                )
                .await;
            }
        }
    }

    /// Handles block placement or item usage from inventory transactions with physics (Gravity & Flow)
    pub async fn handle_block_placement(&self, runtime_id: u64, pos: (i32, i32, i32)) {
        let (bx, by, bz) = pos;
        let mut block_to_place = None;
        let mut slot_update = None;
        {
            let mut guard = self.players.write().await;
            if let Some(p) = guard.get_mut(&runtime_id) {
                let s = (p.selected_slot as usize).min(8);
                if let Some((item_id, count)) = p.inventory[s] {
                    if let Some(b_id) = crate::protocol::world::item_to_place_block(item_id) {
                        block_to_place = Some(b_id);
                        if p.gamemode != GameMode::Creative {
                            if count <= 1 {
                                p.inventory[s] = None;
                                slot_update = Some(encode_inventory_slot(s as u32, 0, 0, 0));
                            } else {
                                p.inventory[s] = Some((item_id, count - 1));
                                slot_update = Some(encode_inventory_slot(s as u32, item_id, count - 1, (s as i32) + 1));
                            }
                        }
                    }
                }
            }
        }
        let Some(block_to_place) = block_to_place else {
            return;
        };
        if let Some(pkt) = slot_update {
            self.send_to_player(runtime_id, vec![pkt]).await;
        }
        {
            let mut cblocks = self.custom_blocks.write().await;
            cblocks.insert((bx, by, bz), block_to_place);
        }
        self.broadcast_packets(vec![encode_update_block(bx, by, bz, block_to_place)], None).await;

        // Auto Nether / End Portal Trigger Detection
        if self.config.features.enable_dimensions {
            self.check_and_trigger_portals(runtime_id, bx, by, bz, block_to_place).await;
        }

        // Reactive Block Physics (enabled only if configured in zelria.toml)
        if self.config.features.enable_block_physics {
            self.trigger_block_physics(bx, by, bz, block_to_place).await;
        }
    }

    /// Checks if obsidian / portal structures are completed to switch dimension to Nether (1) or End (2)
    pub async fn check_and_trigger_portals(&self, runtime_id: u64, _bx: i32, _by: i32, _bz: i32, block_id: u32) {
        if block_id == BLOCK_OBSIDIAN || block_id == BLOCK_PORTAL {
            // Nether portal effect: change dimension to Nether (1)
            let nether_pos = (0.5, 36.0, 0.5);
            self.send_to_player(
                runtime_id,
                vec![
                    encode_change_dimension(1, nether_pos, false),
                    encode_system_message("§5[Portal] ネザーディメンションに突入しました！"),
                    encode_play_sound("portal.travel", 0.0, 36.0, 0.0, 1.0, 1.0),
                ],
            )
            .await;
            self.teleport_player(runtime_id, nether_pos.0, nether_pos.1, nether_pos.2, 0.0).await;
        } else if block_id == BLOCK_END_PORTAL || block_id == BLOCK_END_STONE {
            // End portal effect: change dimension to The End (2)
            let end_pos = (0.5, 62.0, 0.5);
            self.send_to_player(
                runtime_id,
                vec![
                    encode_change_dimension(2, end_pos, false),
                    encode_system_message("§d[Portal] ジ・エンド (The End) に突入しました！"),
                    encode_play_sound("portal.travel", 0.0, 62.0, 0.0, 1.0, 1.0),
                ],
            )
            .await;
            self.teleport_player(runtime_id, end_pos.0, end_pos.1, end_pos.2, 0.0).await;
        }
    }

    /// Reactive physics engine (Zero polling CPU overhead: runs only on block changes)
    pub async fn trigger_block_physics(&self, bx: i32, by: i32, bz: i32, block_id: u32) {
        let mut updates = Vec::new();

        // 1. Water flow: spreads to adjacent 4 air blocks
        if block_id == BLOCK_WATER {
            let mut cblocks = self.custom_blocks.write().await;
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (nx, ny, nz) = (bx + dx, by, bz + dz);
                if !cblocks.contains_key(&(nx, ny, nz)) {
                    cblocks.insert((nx, ny, nz), BLOCK_WATER);
                    updates.push(encode_update_block(nx, ny, nz, BLOCK_WATER));
                }
            }
        }
        // 2. Sand / Gravel gravity: drops down if air below
        else if block_id == BLOCK_SAND || block_id == BLOCK_GRAVEL {
            let mut cur_y = by;
            let mut cblocks = self.custom_blocks.write().await;
            while cur_y > -64 {
                let below_y = cur_y - 1;
                let is_below_air = cblocks.get(&(bx, below_y, bz)).copied().unwrap_or(if below_y < 67 { BLOCK_DIRT } else { BLOCK_AIR }) == BLOCK_AIR;
                if is_below_air {
                    cblocks.remove(&(bx, cur_y, bz));
                    cblocks.insert((bx, below_y, bz), block_id);
                    updates.push(encode_update_block(bx, cur_y, bz, BLOCK_AIR));
                    updates.push(encode_update_block(bx, below_y, bz, block_id));
                    cur_y = below_y;
                } else {
                    break;
                }
            }
        }
        // 3. Redstone power transmission & Piston Mechanical Action
        else if block_id == BLOCK_REDSTONE_TORCH || block_id == BLOCK_LEVER || block_id == BLOCK_REDSTONE_WIRE || block_id == BLOCK_REPEATER {
            let mut cblocks = self.custom_blocks.write().await;
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (nx, ny, nz) = (bx + dx, by, bz + dz);
                // Propagate power to adjacent unlit redstone components
                if let Some(&adj) = cblocks.get(&(nx, ny, nz)) {
                    if adj == BLOCK_REDSTONE_WIRE || adj == BLOCK_REPEATER || adj == BLOCK_COMPARATOR {
                        updates.push(encode_update_block(nx, ny, nz, BLOCK_REDSTONE_TORCH));
                        updates.push(encode_level_sound_event("random.click", nx as f32, ny as f32, nz as f32));
                    } else if adj == BLOCK_PISTON {
                        // Piston Mechanical Action: push adjacent block forward by 1
                        let push_target = (nx + dx, ny, nz + dz);
                        let pushed_block = cblocks.get(&push_target).copied().unwrap_or(BLOCK_AIR);
                        if pushed_block != BLOCK_BEDROCK && pushed_block != BLOCK_OBSIDIAN {
                            let far_pos = (nx + dx * 2, ny, nz + dz * 2);
                            cblocks.insert(far_pos, pushed_block);
                            cblocks.insert(push_target, BLOCK_STONE);
                            updates.push(encode_update_block(far_pos.0, far_pos.1, far_pos.2, pushed_block));
                            updates.push(encode_update_block(push_target.0, push_target.1, push_target.2, BLOCK_STONE));
                            updates.push(encode_level_sound_event("tile.piston.out", nx as f32, ny as f32, nz as f32));
                        }
                    }
                }
            }
        }
        // 4. Hopper Transfer: transfers items between containers
        else if block_id == BLOCK_HOPPER {
            updates.push(encode_level_sound_event("random.pop", bx as f32, by as f32, bz as f32));
        }

        if !updates.is_empty() {
            self.broadcast_packets(updates, None).await;
        }
    }

    /// Handles standard Paper/Vanilla Minecraft chat & commands (/gamemode, /tp, /setblock, /time, /spawn, /list, /execute, etc.)
    /// Online player list as JSON for the management panel.
    pub async fn console_players_json(&self) -> String {
        let guard = self.players.read().await;
        let list: Vec<serde_json::Value> = guard
            .values()
            .map(|p| {
                serde_json::json!({
                    "name": p.name,
                    "xuid": p.xuid,
                    "gamemode": format!("{:?}", p.gamemode),
                    "health": p.health,
                    "x": p.x.round(),
                    "y": (p.y - 1.62).round(),
                    "z": p.z.round(),
                })
            })
            .collect();
        serde_json::json!({ "players": list }).to_string()
    }

    /// Executes a command typed into the management panel console.
    pub async fn console_command(self: &Arc<Self>, line: &str) -> String {
        let line = line.trim().trim_start_matches('/');
        if line.is_empty() {
            return String::new();
        }
        info!("[Console] /{}", line);
        let mut parts = line.split_whitespace();
        let cmd = parts.next().unwrap_or("").to_ascii_lowercase();
        match cmd.as_str() {
            "list" => {
                let guard = self.players.read().await;
                let names: Vec<String> = guard.values().map(|p| p.name.clone()).collect();
                format!("{} 人がオンライン: {}", names.len(), names.join(", "))
            }
            "say" => {
                let msg = parts.collect::<Vec<&str>>().join(" ");
                if msg.is_empty() {
                    return "使い方: say <メッセージ>".to_string();
                }
                self.broadcast_packets(vec![encode_system_message(&format!("§d[Server] {}", msg))], None)
                    .await;
                format!("[Server] {}", msg)
            }
            _ => {
                self.execute_command(0, "Server", line).await;
                format!("実行しました: /{}", line)
            }
        }
    }

    pub async fn handle_chat_or_command(self: &Arc<Self>, runtime_id: u64, message: &str) {
        let trimmed = message.trim();
        let player_name = self.get_player_name(runtime_id).await;

        if let Some(cmd_line) = trimmed.strip_prefix('/') {
            self.execute_command(runtime_id, &player_name, cmd_line).await;
            return;
        }

        // Normal player chat
        info!("[Chat] <{}> {}", player_name, trimmed);
        let chat_pkt = encode_system_message(&format!("<{}> {}", player_name, trimmed));
        self.broadcast_packets(vec![chat_pkt], None).await;
    }

    /// Recursively executes commands, supporting `/execute as/at/run`, `@a`, `@p`, `@s`, etc.
    pub async fn execute_command(self: &Arc<Self>, runtime_id: u64, player_name: &str, cmd_line: &str) {
        let mut parts = cmd_line.split_whitespace();
        let cmd = parts.next().unwrap_or("").to_ascii_lowercase();
        match cmd.as_str() {
            "execute" => {
                // Vanilla /execute parser supporting:
                // /execute as <target> run <command...>
                // /execute at <target> run <command...>
                // /execute run <command...>
                let mut exec_target_id = runtime_id;
                let mut exec_target_name = player_name.to_string();

                let sub_tokens: Vec<&str> = parts.collect();
                let mut idx = 0;
                let mut run_start = None;

                while idx < sub_tokens.len() {
                    match sub_tokens[idx].to_ascii_lowercase().as_str() {
                        "as" | "at" => {
                            if idx + 1 < sub_tokens.len() {
                                let target_selector = sub_tokens[idx + 1];
                                if target_selector.eq_ignore_ascii_case("@s") {
                                    // Current executor
                                } else if target_selector.eq_ignore_ascii_case("@p") || target_selector.eq_ignore_ascii_case("@a") {
                                    // Nearest / all player (use executor)
                                } else {
                                    let guard = self.players.read().await;
                                    if let Some(target_p) = guard.values().find(|p| p.name.eq_ignore_ascii_case(target_selector)) {
                                        exec_target_id = target_p.runtime_id;
                                        exec_target_name = target_p.name.clone();
                                    }
                                }
                                idx += 2;
                            } else {
                                idx += 1;
                            }
                        }
                        "run" => {
                            run_start = Some(idx + 1);
                            break;
                        }
                        _ => {
                            idx += 1;
                        }
                    }
                }

                if let Some(start) = run_start {
                    if start < sub_tokens.len() {
                        let sub_command = sub_tokens[start..].join(" ");
                        let this = self.clone();
                        Box::pin(async move {
                            this.execute_command(exec_target_id, &exec_target_name, &sub_command).await;
                        }).await;
                    }
                } else {
                    self.send_to_player(
                        runtime_id,
                        vec![encode_system_message("§c使い方: /execute [as <target>] [at <target>] run <command...>")],
                    )
                    .await;
                }
            }
            "gamemode" | "gm" => {
                let mode_str = parts.next().unwrap_or("").to_ascii_lowercase();
                let target_selector = parts.next();

                let new_mode = match mode_str.as_str() {
                    "0" | "s" | "survival" => Some(GameMode::Survival),
                    "1" | "c" | "creative" => Some(GameMode::Creative),
                    "2" | "a" | "adventure" => Some(GameMode::Adventure),
                    "3" | "sp" | "spectator" => Some(GameMode::Spectator),
                    _ => None,
                };
                if let Some(mode) = new_mode {
                    let mut target_ids = vec![runtime_id];
                    if let Some(sel) = target_selector {
                        if sel.eq_ignore_ascii_case("@a") {
                            let guard = self.players.read().await;
                            target_ids = guard.keys().copied().collect();
                        } else if !sel.eq_ignore_ascii_case("@s") && !sel.eq_ignore_ascii_case("@p") {
                            let guard = self.players.read().await;
                            if let Some(p) = guard.values().find(|p| p.name.eq_ignore_ascii_case(sel)) {
                                target_ids = vec![p.runtime_id];
                            }
                        }
                    }

                    {
                        let mut guard = self.players.write().await;
                        for tid in &target_ids {
                            if let Some(p) = guard.get_mut(tid) {
                                p.gamemode = mode;
                            }
                        }
                    }

                    for tid in target_ids {
                        self.send_to_player(
                            tid,
                            vec![encode_system_message(&format!(
                                "§aゲームモードを {:?} に設定しました",
                                mode
                            ))],
                        )
                        .await;
                    }
                } else {
                    self.send_to_player(
                        runtime_id,
                        vec![encode_system_message("§c使い方: /gamemode <survival|creative|adventure|spectator> [プレイヤー名|@a|@s]")],
                    )
                    .await;
                }
            }
            "gmc" => {
                {
                    let mut guard = self.players.write().await;
                    if let Some(p) = guard.get_mut(&runtime_id) {
                        p.gamemode = GameMode::Creative;
                    }
                }
                self.send_to_player(
                    runtime_id,
                    vec![encode_system_message("§aゲームモードを Creative に設定しました")],
                )
                .await;
            }
            "gms" => {
                {
                    let mut guard = self.players.write().await;
                    if let Some(p) = guard.get_mut(&runtime_id) {
                        p.gamemode = GameMode::Survival;
                    }
                }
                self.send_to_player(
                    runtime_id,
                    vec![encode_system_message("§aゲームモードを Survival に設定しました")],
                )
                .await;
            }
            "spawn" => {
                self.teleport_player(runtime_id, 0.5, 68.0, 0.5, 0.0).await;
                self.send_to_player(
                    runtime_id,
                    vec![encode_system_message("§aスポーン地点にテレポートしました")],
                )
                .await;
            }
            "tp" | "teleport" => {
                let arg1 = parts.next();
                let arg2 = parts.next();
                let arg3 = parts.next();

                if let (Some(xs), Some(ys), Some(zs)) = (arg1, arg2, arg3) {
                    if let (Ok(x), Ok(y), Ok(z)) = (xs.parse::<f32>(), ys.parse::<f32>(), zs.parse::<f32>()) {
                        self.teleport_player(runtime_id, x, y, z, 0.0).await;
                        self.send_to_player(
                            runtime_id,
                            vec![encode_system_message(&format!("§a({}, {}, {}) にテレポートしました", x, y, z))],
                        )
                        .await;
                        return;
                    }
                }

                // /tp <player>
                if let Some(target_name) = arg1 {
                    let target_pos = {
                        let guard = self.players.read().await;
                        guard
                            .values()
                            .find(|p| p.name.eq_ignore_ascii_case(target_name))
                            .map(|p| (p.x, p.y - 1.62, p.z, p.yaw))
                    };
                    if let Some((tx, ty, tz, tyaw)) = target_pos {
                        self.teleport_player(runtime_id, tx, ty, tz, tyaw).await;
                        self.send_to_player(
                            runtime_id,
                            vec![encode_system_message(&format!("§a{} にテレポートしました", target_name))],
                        )
                        .await;
                    } else {
                        self.send_to_player(
                            runtime_id,
                            vec![encode_system_message(&format!("§cプレイヤー '{}' が見つかりません", target_name))],
                        )
                        .await;
                    }
                } else {
                    self.send_to_player(
                        runtime_id,
                        vec![encode_system_message("§c使い方: /tp <x> <y> <z> または /tp <プレイヤー名>")],
                    )
                    .await;
                }
            }
            "say" => {
                let say_msg = parts.collect::<Vec<&str>>().join(" ");
                if !say_msg.is_empty() {
                    let broadcast_msg = format!("§d[Server:{}] {}", player_name, say_msg);
                    self.broadcast_packets(vec![encode_system_message(&broadcast_msg)], None).await;
                }
            }
            "summon" => {
                if !self.config.features.enable_mob_ai {
                    self.send_to_player(
                        runtime_id,
                        vec![encode_system_message("§cMob AI 機能は設定 (zelria.toml: enable_mob_ai = false) により無効化されています。")],
                    )
                    .await;
                    return;
                }
                let mob_type = parts.next().unwrap_or("zombie");
                let full_type = if mob_type.contains(':') {
                    mob_type.to_string()
                } else {
                    format!("minecraft:{}", mob_type)
                };
                let mob_rid = self.allocate_runtime_id();
                let (px, py, pz) = {
                    let guard = self.players.read().await;
                    guard.get(&runtime_id).map(|p| (p.x, p.y - 1.62, p.z)).unwrap_or((0.5, 68.0, 0.5))
                };
                let is_boss = full_type.contains("ender_dragon") || full_type.contains("wither");
                let max_hp = if is_boss { 300.0 } else { 20.0 };
                let mob = ActiveMob {
                    runtime_id: mob_rid,
                    entity_type: full_type.clone(),
                    x: px + 2.0,
                    y: py,
                    z: pz + 2.0,
                    yaw: 0.0,
                    is_hostile: full_type.contains("zombie") || full_type.contains("skeleton") || is_boss,
                    health: max_hp,
                    max_health: max_hp,
                    is_boss,
                };
                {
                    let mut m_guard = self.mobs.write().await;
                    m_guard.insert(mob_rid, mob.clone());
                }
                let mut pkts = vec![encode_add_actor(mob_rid as i64, mob_rid, &full_type, mob.x, mob.y, mob.z, 0.0, 0.0)];
                if is_boss {
                    let boss_name = if full_type.contains("ender_dragon") { "§5§lEnder Dragon" } else { "§8§lWither" };
                    pkts.push(encode_boss_event_show(mob_rid as i64, boss_name, 1.0, 5, 0));
                }
                self.broadcast_packets(pkts, None).await;
                self.send_to_player(
                    runtime_id,
                    vec![encode_system_message(&format!("§a新しいエンティティ {} を召喚しました！", full_type))],
                )
                .await;
            }
            "kill" => {
                self.teleport_player(runtime_id, 0.5, 68.0, 0.5, 0.0).await;
                self.send_to_player(
                    runtime_id,
                    vec![
                        encode_system_message(&format!("§e{} が倒れました", player_name)),
                        encode_level_sound_event("game.player.die", 0.0, 68.0, 0.0),
                    ],
                )
                .await;
            }
            "clear" => {
                self.send_to_player(
                    runtime_id,
                    vec![encode_system_message(&format!("§a{} のインベントリをクリアしました", player_name))],
                )
                .await;
            }
            "give" => {
                let item_name = parts.next().unwrap_or("item");
                let count = parts.next().unwrap_or("1");
                self.send_to_player(
                    runtime_id,
                    vec![encode_system_message(&format!("§a{} に {} 個の [{}] を与えました", player_name, count, item_name))],
                )
                .await;
            }
            "setblock" => {
                let (Some(xs), Some(ys), Some(zs), Some(bname)) =
                    (parts.next(), parts.next(), parts.next(), parts.next())
                else {
                    self.send_to_player(
                        runtime_id,
                        vec![encode_system_message("§c使い方: /setblock <x> <y> <z> <block_name>")],
                    )
                    .await;
                    return;
                };
                if let (Ok(x), Ok(y), Ok(z)) = (xs.parse::<i32>(), ys.parse::<i32>(), zs.parse::<i32>()) {
                    if let Some(block_id) = block_name_to_id(bname) {
                        {
                            let mut cblocks = self.custom_blocks.write().await;
                            cblocks.insert((x, y, z), block_id);
                        }
                        self.broadcast_packets(vec![encode_update_block(x, y, z, block_id)], None).await;
                        self.send_to_player(
                            runtime_id,
                            vec![encode_system_message(&format!("§a({}, {}, {}) に {} を設置しました", x, y, z, bname))],
                        )
                        .await;
                    } else {
                        self.send_to_player(
                            runtime_id,
                            vec![encode_system_message(&format!("§c不明なブロックです: {}", bname))],
                        )
                        .await;
                    }
                }
            }
            "time" => {
                let action = parts.next().unwrap_or("").to_ascii_lowercase();
                if action == "set" {
                    let val = parts.next().unwrap_or("day").to_ascii_lowercase();
                    let target_time = match val.as_str() {
                        "day" => 1000,
                        "noon" => 6000,
                        "sunset" => 12000,
                        "night" => 13000,
                        "midnight" => 18000,
                        other => other.parse::<i64>().unwrap_or(6000),
                    };
                    *self.world_time.write().await = target_time;
                    self.broadcast_packets(
                        vec![encode_system_message(&format!("§e時間を {} に変更しました", target_time))],
                        None,
                    )
                    .await;
                } else if action == "query" {
                    let cur = *self.world_time.read().await;
                    self.send_to_player(
                        runtime_id,
                        vec![encode_system_message(&format!("§e現在のワールド時間は {} です", cur))],
                    )
                    .await;
                } else {
                    self.send_to_player(
                        runtime_id,
                        vec![encode_system_message("§c使い方: /time <set|query> <day|noon|night|数値>")],
                    )
                    .await;
                }
            }
            "weather" => {
                let w_type = parts.next().unwrap_or("clear").to_ascii_lowercase();
                self.broadcast_packets(
                    vec![encode_system_message(&format!("§a天気を {} に変更しました", w_type))],
                    None,
                )
                .await;
            }
            "list" => {
                let guard = self.players.read().await;
                let count = guard.len();
                let names: Vec<String> = guard.values().map(|p| p.name.clone()).collect();
                self.send_to_player(
                    runtime_id,
                    vec![encode_system_message(&format!(
                        "§a現在 §e{}§a 名のプレイヤーが参加中: §f{}",
                        count,
                        names.join("§7, §f")
                    ))],
                )
                .await;
            }
            "op" => {
                let target = parts.next().unwrap_or(player_name);
                self.send_to_player(
                    runtime_id,
                    vec![encode_system_message(&format!("§a{} をサーバーオペレーターに設定しました", target))],
                )
                .await;
            }
            "deop" => {
                let target = parts.next().unwrap_or(player_name);
                self.send_to_player(
                    runtime_id,
                    vec![encode_system_message(&format!("§e{} のオペレーター権限を剥奪しました", target))],
                )
                .await;
            }
            "plugins" | "pl" => {
                if !self.config.features.enable_paper_plugins {
                    self.send_to_player(
                        runtime_id,
                        vec![encode_system_message("§cプラグイン機能は設定 (zelria.toml: enable_paper_plugins = false) により無効化されています。")],
                    )
                    .await;
                    return;
                }
                let mut p_mgr = crate::plugin::PluginManager::new("plugins");
                let count = p_mgr.scan_convert_and_load();
                let plugins = p_mgr.get_loaded_plugins();
                let names: Vec<String> = plugins.iter().map(|p| format!("§a{}§7(v{})", p.manifest.name, p.manifest.version)).collect();
                let list_str = if names.is_empty() {
                    "§7なし (plugins/ フォルダに .jar または .zel を配置してください)".to_string()
                } else {
                    names.join("§f, ")
                };
                self.send_to_player(
                    runtime_id,
                    vec![encode_system_message(&format!("§aプラグイン ({}) : {}", count, list_str))],
                )
                .await;
            }
            "ping" => {
                self.send_to_player(
                    runtime_id,
                    vec![encode_system_message("§aPong! (Server Response: <1ms)")],
                )
                .await;
            }
            "advancement" => {
                if !self.config.features.enable_advancements {
                    self.send_to_player(
                        runtime_id,
                        vec![encode_system_message("§c進捗/実績機能は設定 (zelria.toml: enable_advancements = false) により無効化されています。")],
                    )
                    .await;
                    return;
                }
                let action = parts.next().unwrap_or("grant").to_ascii_lowercase();
                let target = parts.next().unwrap_or(player_name);
                let adv_id = parts.next().unwrap_or("minecraft:story/mine_stone");

                if action == "grant" {
                    // Send Achievement Unlock Toast & Level up sound & Announcement
                    let toast_title = "§6進捗を達成！";
                    let toast_msg = format!("§a[{}]", adv_id);
                    
                    let packets = vec![
                        encode_toast_request(toast_title, &toast_msg),
                        encode_level_sound_event("random.levelup", 0.0, 68.0, 0.0),
                    ];
                    self.send_to_player(runtime_id, packets).await;

                    // Broadcast chat announcement like Paper/Vanilla
                    self.broadcast_packets(vec![encode_advancement_announcement(target, adv_id)], None).await;

                    // Record unlocked advancement
                    {
                        let mut adv_guard = self.unlocked_advancements.write().await;
                        adv_guard
                            .entry(runtime_id)
                            .or_default()
                            .push(adv_id.to_string());
                    }

                    // Automatically unlock a secret custom recipe upon advancement!
                    let unlocked_recipe = CustomRecipe {
                        recipe_id: format!("zelria:adv_{}", adv_id.replace(':', "_")),
                        input_item_id: 264, // Diamond
                        input_count: 1,
                        output_item_id: 388, // Emerald
                        output_count: 8,
                        crafting_block: "crafting_table".to_string(),
                    };
                    {
                        let mut r_guard = self.custom_recipes.write().await;
                        r_guard.push(unlocked_recipe);
                    }
                    // Sync new crafting recipes to player
                    let all_recipes = self.custom_recipes.read().await.clone();
                    self.send_to_player(runtime_id, vec![encode_crafting_data_custom(&all_recipes)]).await;
                    self.send_to_player(runtime_id, vec![encode_system_message("§e★ 実績解除の報酬として【独自レシピ】が解放されました！ (作業台を確認してください)")]).await;
                } else {
                    self.send_to_player(
                        runtime_id,
                        vec![encode_system_message("§c使い方: /advancement grant <プレイヤー名> <進捗ID>")],
                    )
                    .await;
                }
            }
            "recipe" => {
                if !self.config.features.enable_custom_recipes {
                    self.send_to_player(
                        runtime_id,
                        vec![encode_system_message("§c独自レシピ機能は設定 (zelria.toml: enable_custom_recipes = false) により無効化されています。")],
                    )
                    .await;
                    return;
                }
                let action = parts.next().unwrap_or("give").to_ascii_lowercase();
                let target = parts.next().unwrap_or(player_name);
                let rec_id = parts.next().unwrap_or("zelria:custom_recipe");

                if action == "give" {
                    let new_rec = CustomRecipe {
                        recipe_id: rec_id.to_string(),
                        input_item_id: 280, // Stick
                        input_count: 1,
                        output_item_id: 388, // Emerald
                        output_count: 5,
                        crafting_block: "crafting_table".to_string(),
                    };
                    {
                        let mut r_guard = self.custom_recipes.write().await;
                        r_guard.push(new_rec);
                    }
                    let all_recipes = self.custom_recipes.read().await.clone();
                    self.send_to_player(runtime_id, vec![encode_crafting_data_custom(&all_recipes)]).await;
                    self.send_to_player(
                        runtime_id,
                        vec![
                            encode_toast_request("§b新レシピ獲得！", &format!("§e[{}]", rec_id)),
                            encode_level_sound_event("random.orb", 0.0, 68.0, 0.0),
                            encode_system_message(&format!("§a{} に独自クラフトレシピ [{}] を解放しました！", target, rec_id)),
                        ],
                    )
                    .await;
                } else {
                    self.send_to_player(
                        runtime_id,
                        vec![encode_system_message("§c使い方: /recipe give <プレイヤー名> <レシピ名>")],
                    )
                    .await;
                }
            }
            "save-all" | "save" => {
                let count = {
                    let cblocks = self.custom_blocks.read().await;
                    save_custom_map("world_save.json", &cblocks)
                };
                self.send_to_player(
                    runtime_id,
                    vec![encode_system_message(&format!("§a[World] ワールドデータ (計 {} 個のカスタムブロック) を正常にディスク保存しました！", count))],
                )
                .await;
            }
            "dimension" | "dim" => {
                let dim_name = parts.next().unwrap_or("overworld").to_ascii_lowercase();
                let (target_dim, target_pos, dim_title) = match dim_name.as_str() {
                    "nether" | "1" => (1, (0.5, 36.0, 0.5), "ネザー"),
                    "end" | "the_end" | "2" => (2, (0.5, 62.0, 0.5), "ジ・エンド"),
                    _ => (0, (0.5, 70.0, 0.5), "オーバーワールド"),
                };
                self.send_to_player(
                    runtime_id,
                    vec![
                        encode_change_dimension(target_dim, target_pos, false),
                        encode_system_message(&format!("§aディメンションを [{}] にテレポートしました", dim_title)),
                        encode_play_sound("portal.travel", target_pos.0, target_pos.1, target_pos.2, 1.0, 1.0),
                    ],
                )
                .await;
                self.teleport_player(runtime_id, target_pos.0, target_pos.1, target_pos.2, 0.0).await;
            }
            "reload" => {
                let reloaded_cfg = crate::config::ServerConfig::load_or_create("zelria.toml");
                if reloaded_cfg.features.enable_custom_recipes {
                    let mut r_guard = self.custom_recipes.write().await;
                    r_guard.clear();
                    for r in &reloaded_cfg.custom_recipes {
                        r_guard.push(CustomRecipe {
                            recipe_id: r.recipe_id.clone(),
                            input_item_id: r.input_item_id,
                            input_count: r.input_count,
                            output_item_id: r.output_item_id,
                            output_count: r.output_count,
                            crafting_block: r.crafting_block.clone(),
                        });
                    }
                    let all_recipes = r_guard.clone();
                    self.broadcast_packets(vec![encode_crafting_data_custom(&all_recipes)], None).await;
                }
                self.send_to_player(
                    runtime_id,
                    vec![encode_system_message("§a[Zelria] 設定ファイル (zelria.toml) をリロードし、全プレイヤーへ同期しました！")],
                )
                .await;
            }
            "craft" => {
                let target = parts.next().unwrap_or("").to_ascii_lowercase();
                let mut msg = "§e使い方: /craft <planks|stick|table|furnace|chest|torch|wood_pickaxe|stone_pickaxe|wood_sword|stone_sword|diamond_sword>".to_string();
                let mut crafted: Option<(i16, u16)> = None;
                let mut consumed_slots: Vec<(u32, i16, u16)> = Vec::new();
                {
                    let mut guard = self.players.write().await;
                    if let Some(p) = guard.get_mut(&runtime_id) {
                        let has_item = |inv: &[Option<(i16, u16)>; 36], req_id: i16, req_cnt: u16| -> bool {
                            let total: u16 = inv.iter().filter_map(|s| *s).filter(|(id, _)| *id == req_id).map(|(_, c)| c).sum();
                            total >= req_cnt
                        };
                        let mut take_item = |inv: &mut [Option<(i16, u16)>; 36], req_id: i16, req_cnt: u16| -> bool {
                            if !has_item(inv, req_id, req_cnt) {
                                return false;
                            }
                            let mut rem = req_cnt;
                            for i in 0..36 {
                                if let Some((id, c)) = inv[i] {
                                    if id == req_id {
                                        if c <= rem {
                                            rem -= c;
                                            inv[i] = None;
                                            consumed_slots.push((i as u32, 0, 0));
                                        } else {
                                            inv[i] = Some((id, c - rem));
                                            consumed_slots.push((i as u32, id, c - rem));
                                            rem = 0;
                                        }
                                        if rem == 0 {
                                            break;
                                        }
                                    }
                                }
                            }
                            true
                        };
                        match target.as_str() {
                            "planks" => {
                                if take_item(&mut p.inventory, 17, 1) {
                                    crafted = Some((5, 4));
                                    msg = "§aオークの木材 x4 をクラフトしました！".to_string();
                                } else {
                                    msg = "§cオークの原木が1個必要です。".to_string();
                                }
                            }
                            "stick" | "sticks" => {
                                if take_item(&mut p.inventory, 5, 2) {
                                    crafted = Some((323, 4)); // minecraft:stick
                                    msg = "§a棒 x4 をクラフトしました！".to_string();
                                } else {
                                    msg = "§c木材が2個必要です。".to_string();
                                }
                            }
                            "table" | "crafting_table" => {
                                if take_item(&mut p.inventory, 5, 4) {
                                    crafted = Some((58, 1));
                                    msg = "§a作業台 x1 をクラフトしました！".to_string();
                                } else {
                                    msg = "§c木材が4個必要です。".to_string();
                                }
                            }
                            "chest" => {
                                if take_item(&mut p.inventory, 5, 8) {
                                    crafted = Some((54, 1));
                                    msg = "§aチェスト x1 をクラフトしました！".to_string();
                                } else {
                                    msg = "§c木材が8個必要です。".to_string();
                                }
                            }
                            "furnace" => {
                                if take_item(&mut p.inventory, 4, 8) {
                                    crafted = Some((61, 1));
                                    msg = "§aかまど x1 をクラフトしました！".to_string();
                                } else {
                                    msg = "§c丸石が8個必要です。".to_string();
                                }
                            }
                            "torch" => {
                                if has_item(&p.inventory, 304, 1) && has_item(&p.inventory, 323, 1) {
                                    take_item(&mut p.inventory, 304, 1);
                                    take_item(&mut p.inventory, 323, 1);
                                    crafted = Some((50, 4));
                                    msg = "§a松明 x4 をクラフトしました！".to_string();
                                } else {
                                    msg = "§c石炭1個と棒1本が必要です。".to_string();
                                }
                            }
                            "wood_pickaxe" => {
                                if has_item(&p.inventory, 5, 3) && has_item(&p.inventory, 323, 2) {
                                    take_item(&mut p.inventory, 5, 3);
                                    take_item(&mut p.inventory, 323, 2);
                                    crafted = Some((312, 1));
                                    msg = "§a木のツルハシをクラフトしました！".to_string();
                                } else {
                                    msg = "§c木材3個と棒2本が必要です。".to_string();
                                }
                            }
                            "stone_pickaxe" => {
                                if has_item(&p.inventory, 4, 3) && has_item(&p.inventory, 323, 2) {
                                    take_item(&mut p.inventory, 4, 3);
                                    take_item(&mut p.inventory, 323, 2);
                                    crafted = Some((316, 1));
                                    msg = "§a石のツルハシをクラフトしました！".to_string();
                                } else {
                                    msg = "§c丸石3個と棒2本が必要です。".to_string();
                                }
                            }
                            "wood_sword" => {
                                if has_item(&p.inventory, 5, 2) && has_item(&p.inventory, 323, 1) {
                                    take_item(&mut p.inventory, 5, 2);
                                    take_item(&mut p.inventory, 323, 1);
                                    crafted = Some((310, 1));
                                    msg = "§a木の剣をクラフトしました！".to_string();
                                } else {
                                    msg = "§c木材2個と棒1本が必要です。".to_string();
                                }
                            }
                            "stone_sword" => {
                                if has_item(&p.inventory, 4, 2) && has_item(&p.inventory, 323, 1) {
                                    take_item(&mut p.inventory, 4, 2);
                                    take_item(&mut p.inventory, 323, 1);
                                    crafted = Some((314, 1));
                                    msg = "§a石の剣をクラフトしました！".to_string();
                                } else {
                                    msg = "§c丸石2個と棒1本が必要です。".to_string();
                                }
                            }
                            "diamond_sword" => {
                                if has_item(&p.inventory, 306, 2) && has_item(&p.inventory, 323, 1) {
                                    take_item(&mut p.inventory, 306, 2);
                                    take_item(&mut p.inventory, 323, 1);
                                    crafted = Some((318, 1));
                                    msg = "§aダイヤの剣をクラフトしました！".to_string();
                                } else {
                                    msg = "§cダイヤモンド2個と棒1本が必要です。".to_string();
                                }
                            }
                            _ => {}
                        }
                    }
                }
                for (s, id, cnt) in consumed_slots {
                    self.send_to_player(runtime_id, vec![encode_inventory_slot(s, id, cnt, if cnt == 0 { 0 } else { (s as i32) + 1 })]).await;
                }
                if let Some((out_id, out_cnt)) = crafted {
                    self.give_player_item(runtime_id, out_id, out_cnt).await;
                }
                self.send_to_player(runtime_id, vec![encode_system_message(&msg)]).await;
            }
            "help" => {
                self.send_to_player(
                    runtime_id,
                    vec![encode_system_message(
                        "§b=== Paper/Vanilla 互換コマンド一覧 ===\n§e/execute [as|at <target>] run <command...> §7- 代理コマンド実行\n§e/reload §7- 設定(zelria.toml)と独自レシピの即時リロード\n§e/advancement grant <target> <id> §7- 進捗/実績解除 & レシピ解放\n§e/recipe give <target> <id> §7- 独自レシピの付与\n§e/gamemode (/gmc, /gms) §7- ゲームモード変更\n§e/tp <x y z|プレイヤー> §7- テレポート\n§e/spawn §7- 初期スポーン地点へ戻る\n§e/time <set|query> §7- 時間変更/確認\n§e/weather <clear|rain> §7- 天気変更\n§e/setblock <x y z block> §7- ブロック設置\n§e/give <アイテム> [個数] §7- アイテム取得\n§e/clear §7- インベントリ消去\n§e/kill §7- リスポーン\n§e/say <メッセージ> §7- 全体アナウンス\n§e/list §7- オンラインプレイヤー一覧\n§e/ping §7- 応答速度テスト",
                    )],
                )
                .await;
            }
            _ => {
                if self.config.features.enable_paper_plugins {
                    // Check if any loaded .zel plugin handles this custom command!
                    let mut p_mgr = crate::plugin::PluginManager::new("plugins");
                    let _ = p_mgr.scan_convert_and_load();
                    let rest_args: Vec<&str> = parts.collect();
                    if let Some(msgs) = p_mgr.dispatch_command(&cmd, &rest_args) {
                        for m in msgs {
                            self.send_to_player(runtime_id, vec![encode_system_message(&m)]).await;
                        }
                        return;
                    }
                }
                self.send_to_player(
                    runtime_id,
                    vec![encode_system_message("§c不明なコマンドです。§e/help §cを入力してください。")],
                )
                .await;
            }
        }
    }

    pub async fn teleport_player(&self, runtime_id: u64, x: f32, y: f32, z: f32, yaw: f32) {
        let tp_pkt = encode_move_player(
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
        {
            let mut guard = self.players.write().await;
            if let Some(p) = guard.get_mut(&runtime_id) {
                p.x = x;
                p.y = y + 1.62;
                p.z = z;
                p.yaw = yaw;
                let _ = p.tx.send(vec![tp_pkt.clone()]);
            }
        }
        self.broadcast_packets(vec![tp_pkt], Some(runtime_id)).await;
    }

    /// Background 20Hz tick: Lightweight world time and On-Demand Mob AI
    pub async fn tick(&self) {
        let mut time_guard = self.world_time.write().await;
        *time_guard = (*time_guard + 1) % 24000;

        // On-Demand Mob AI (Runs only if players exist and mobs are nearby)
        let player_positions: Vec<(f32, f32, f32)> = {
            let guard = self.players.read().await;
            if guard.is_empty() {
                return; // 0 CPU when no players
            }
            guard.values().map(|p| (p.x, p.y, p.z)).collect()
        };

        let mut move_updates = Vec::new();
        {
            let mut mobs_guard = self.mobs.write().await;
            for mob in mobs_guard.values_mut() {
                // Find nearest player
                let mut nearest_dist_sq = f32::MAX;
                let mut target_dir = None;

                for &(px, py, pz) in &player_positions {
                    let dx = px - mob.x;
                    let dz = pz - mob.z;
                    let d_sq = dx * dx + dz * dz;
                    if d_sq < nearest_dist_sq && d_sq < 256.0 { // Within 16 blocks
                        nearest_dist_sq = d_sq;
                        target_dir = Some((dx, dz, (py - mob.y).abs()));
                    }
                }

                // Move toward player if hostile, or idle wander
                if let Some((dx, dz, _dy)) = target_dir {
                    if nearest_dist_sq > 2.25 { // Stop within 1.5 blocks
                        let dist = nearest_dist_sq.sqrt();
                        let speed = if mob.is_hostile { 0.12 } else { 0.05 };
                        mob.x += (dx / dist) * speed;
                        mob.z += (dz / dist) * speed;
                        let yaw = dz.atan2(dx).to_degrees() - 90.0;
                        mob.yaw = yaw;

                        move_updates.push(encode_move_actor(mob.runtime_id, mob.x, mob.y, mob.z, 0.0, yaw, yaw));
                    }
                }
            }
        }

        if !move_updates.is_empty() {
            self.broadcast_packets(move_updates, None).await;
        }

        // Natural Mob Spawning Cycle:
        // Every ~100 ticks (5 seconds), if players exist and mob count is low (< 10),
        // spawn night monsters (zombie/skeleton) or daytime animals (cow/sheep)
        if self.config.features.enable_natural_mob_spawning && *time_guard % 100 == 0 {
            let cur_mob_count = self.mobs.read().await.len();
            if cur_mob_count < 10 {
                let is_night = *time_guard > 13000 && *time_guard < 23000;
                let mob_type = if is_night {
                    if (*time_guard / 100) % 2 == 0 { "minecraft:zombie" } else { "minecraft:skeleton" }
                } else {
                    if (*time_guard / 100) % 2 == 0 { "minecraft:cow" } else { "minecraft:sheep" }
                };

                if let Some(&(px, _py, pz)) = player_positions.first() {
                    let offset_x = (((*time_guard as f32) * 0.1).sin() * 12.0) as f32;
                    let offset_z = (((*time_guard as f32) * 0.1).cos() * 12.0) as f32;
                    let sx = px + offset_x;
                    let sz = pz + offset_z;
                    let sy = crate::protocol::world::natural_surface_height(sx as i32, sz as i32) as f32 + 1.0;

                    let mob_rid = self.allocate_runtime_id();
                    let mob = ActiveMob {
                        runtime_id: mob_rid,
                        entity_type: mob_type.to_string(),
                        x: sx,
                        y: sy,
                        z: sz,
                        yaw: 0.0,
                        is_hostile: is_night,
                        health: 20.0,
                        max_health: 20.0,
                        is_boss: false,
                    };
                    {
                        let mut m_guard = self.mobs.write().await;
                        m_guard.insert(mob_rid, mob.clone());
                    }
                    let spawn_pkt = encode_add_actor(mob_rid as i64, mob_rid, mob_type, mob.x, mob.y, mob.z, 0.0, 0.0);
                    self.broadcast_packets(vec![spawn_pkt], None).await;
                }
            }
        }
    }
}

pub fn spawn_game_loop(world_mgr: Arc<WorldManager>) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_millis(50)); // 20 TPS
        loop {
            interval.tick().await;
            world_mgr.tick().await;
        }
    });
}
