pub mod ice_router;
pub mod identity;
pub mod peer;
pub mod session;

use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit, generic_array::GenericArray};
use aes::Aes256;
use bytes::Bytes;
use hmac::{Hmac, Mac};
use rand::Rng;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr};
use std::sync::{
    Arc, LazyLock,
    atomic::{AtomicU32, Ordering},
};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::{Mutex, mpsc};
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, trace, warn};
use webrtc::peer_connection::RTCIceCandidateInit;

use crate::config::ServerConfig;
use crate::game::{ConnectedPlayer, GameMode, WorldManager};
use crate::nethernet::ice_router::{IceRouter, IceSocket};
use crate::nethernet::identity::create_identity_key;
use crate::nethernet::peer::{NetherNetState, negotiate, negotiate_direct};
use crate::nethernet::session::{IncomingSession, NetherNetSession};
use crate::protocol::{
    decode_batch, encode_batch,
    packets::*,
    world::encode_world_chunk,
};
use uuid::Uuid;

pub const DISCOVERY_PORT: u16 = 7551;
const CHECKSUM_SIZE: usize = 32;
const HEADER_SIZE: usize = 18;
const REQUEST_PACKET: u16 = 0;
const RESPONSE_PACKET: u16 = 1;
const MESSAGE_PACKET: u16 = 2;
const SERVER_DATA_VERSION: u8 = 7;

type ConnectionKey = (u64, u64);

static KEY: LazyLock<[u8; 32]> = LazyLock::new(|| {
    let mut hasher = Sha256::new();
    hasher.update(0xdeadbeef_u64.to_le_bytes());
    hasher.finalize().into()
});

pub struct NetherNetDiscoveryServer {
    config: ServerConfig,
    network_id: u64,
    advertisement_id: u64,
    state: NetherNetState,
    incoming_rx: Mutex<mpsc::Receiver<IncomingSession>>,
    lan_candidates: Arc<Mutex<HashMap<ConnectionKey, mpsc::UnboundedSender<RTCIceCandidateInit>>>>,
    online_players: Arc<AtomicU32>,
    world_mgr: Arc<WorldManager>,
}

impl NetherNetDiscoveryServer {
    pub async fn new(
        config: ServerConfig,
        ice_socket: IceSocket,
        online_players: Arc<AtomicU32>,
        world_mgr: Arc<WorldManager>,
    ) -> std::io::Result<Self> {
        let mut rng = rand::thread_rng();
        let stop_token = CancellationToken::new();
        let ice_router = Arc::new(IceRouter::bind(ice_socket, stop_token.clone()).await?);
        let ice_local_addr = ice_router.public_addr();
        let (incoming_tx, incoming_rx) = mpsc::channel(128);
        let identity_key = create_identity_key();

        let external_ip = std::env::var("ZELRIA_EXTERNAL_IP")
            .ok()
            .and_then(|s| s.trim().parse::<IpAddr>().ok());
        let state = NetherNetState {
            incoming: incoming_tx,
            identity_key,
            stun_servers: Arc::new(Vec::new()),
            ice_local_addr,
            external_ip,
            ice_router,
            stop_token,
        };

        Ok(Self {
            config,
            network_id: rng.r#gen(),
            advertisement_id: rng.r#gen(),
            state,
            incoming_rx: Mutex::new(incoming_rx),
            lan_candidates: Arc::new(Mutex::new(HashMap::new())),
            online_players,
            world_mgr,
        })
    }

    pub async fn run(&self) -> std::io::Result<()> {
        tokio::try_join!(
            self.run_udp_discovery(),
            self.run_http_signaling(),
            self.run_session_acceptor()
        )?;
        Ok(())
    }

    async fn run_session_acceptor(&self) -> std::io::Result<()> {
        loop {
            let Some((session, addr)) = self.incoming_rx.lock().await.recv().await else {
                break;
            };
            let online_players = self.online_players.clone();
            let world_mgr = self.world_mgr.clone();
            tokio::spawn(async move {
                online_players.fetch_add(1, Ordering::Relaxed);
                info!("[Zelria] Starting Bedrock session handler for {}", addr);
                handle_bedrock_session(session, world_mgr).await;
                online_players.fetch_sub(1, Ordering::Relaxed);
                info!("[Zelria] Bedrock session ended for {}", addr);
            });
        }
        Ok(())
    }

    async fn run_http_signaling(&self) -> std::io::Result<()> {
        let bind_addr = format!("{}:{}", self.config.bind_address, self.config.port);
        let listener = TcpListener::bind(&bind_addr).await?;
        info!(
            "ZelriaEngine NetherNet HTTP Signaling (/v1/join) bound to TCP {}",
            bind_addr
        );

        loop {
            let (mut stream, peer_addr) = listener.accept().await?;
            let cfg = self.config.clone();
            let state = self.state.clone();
            let online_players = self.online_players.clone();

            tokio::spawn(async move {
                let mut buf = Vec::with_capacity(8192);
                let mut temp = [0u8; 4096];
                let mut header_end = None;
                let mut content_length = 0usize;

                loop {
                    let Ok(n) = stream.read(&mut temp).await else {
                        return;
                    };
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&temp[..n]);
                    if header_end.is_none() {
                        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            let h_end = pos + 4;
                            header_end = Some(h_end);
                            let headers_str = String::from_utf8_lossy(&buf[..h_end]);
                            for line in headers_str.lines() {
                                if let Some((k, v)) = line.split_once(':')
                                    && k.trim().eq_ignore_ascii_case("content-length")
                                    && let Ok(len) = v.trim().parse::<usize>()
                                {
                                    content_length = len;
                                }
                            }
                        }
                    }
                    if let Some(h_end) = header_end
                        && buf.len() >= h_end + content_length
                    {
                        break;
                    }
                    if buf.len() > 256 * 1024 {
                        return;
                    }
                }

                let Some(h_end) = header_end else {
                    return;
                };
                let headers_str = String::from_utf8_lossy(&buf[..h_end]);
                let first_line = headers_str.lines().next().unwrap_or("");
                info!("[NetherNet HTTP] Request from {}: {}", peer_addr, first_line);

                if first_line.starts_with("GET /v1/join") {
                    let online = online_players.load(Ordering::Relaxed);
                    let body = format!(
                        r#"{{"name":"{}","protocol":{},"version":"{}","level":"{}","players":{},"maxPlayers":{},"gameType":2}}"#,
                        cfg.motd_line1,
                        cfg.protocol_version,
                        cfg.minecraft_version,
                        cfg.motd_line2,
                        online,
                        cfg.max_players
                    );
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                } else if first_line.starts_with("POST /v1/join/") {
                    let body_bytes = &buf[h_end..];
                    let Ok(offer) = String::from_utf8(body_bytes.to_vec()) else {
                        let resp = "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                        let _ = stream.write_all(resp.as_bytes()).await;
                        return;
                    };

                    // Extract advertised IP from Host header or local stream address
                    let mut advertised_ip: Option<IpAddr> = None;
                    for line in headers_str.lines() {
                        if let Some((k, v)) = line.split_once(':')
                            && k.trim().eq_ignore_ascii_case("host")
                        {
                            let host_val = v.trim();
                            let ip_part = host_val.split(':').next().unwrap_or(host_val);
                            if let Ok(ip) = ip_part.parse::<IpAddr>() {
                                advertised_ip = Some(ip);
                            }
                        }
                    }
                    if advertised_ip.is_none() {
                        advertised_ip = state.external_ip;
                    }
                    if advertised_ip.is_none()
                        && let Ok(local_addr) = stream.local_addr()
                        && !local_addr.ip().is_unspecified()
                    {
                        advertised_ip = Some(local_addr.ip());
                    }

                    info!(
                        "[NetherNet HTTP] Negotiating SDP offer ({} bytes) for {} (advertised_ip: {:?})",
                        offer.len(),
                        peer_addr,
                        advertised_ip
                    );

                    match Box::pin(negotiate_direct(&state, peer_addr, &offer, advertised_ip)).await
                    {
                        Ok((answer, _session)) => {
                            info!(
                                "[NetherNet HTTP] Returning SDP answer ({} bytes) to {}",
                                answer.len(),
                                peer_addr
                            );
                            let resp = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/sdp\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                answer.len(),
                                answer
                            );
                            let _ = stream.write_all(resp.as_bytes()).await;
                        }
                        Err(err) => {
                            warn!(
                                "[NetherNet HTTP] SDP negotiation failed for {}: {}",
                                peer_addr, err
                            );
                            let resp = format!(
                                "HTTP/1.1 400 Bad Request\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                err.len(),
                                err
                            );
                            let _ = stream.write_all(resp.as_bytes()).await;
                        }
                    }
                } else {
                    let resp =
                        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    let _ = stream.write_all(resp.as_bytes()).await;
                }
            });
        }
    }

    async fn run_udp_discovery(&self) -> std::io::Result<()> {
        let bind_addr = format!("{}:{}", self.config.bind_address, DISCOVERY_PORT);
        let socket = match UdpSocket::bind(&bind_addr).await {
            Ok(s) => Arc::new(s),
            Err(e) => {
                warn!("[NetherNet] LAN Discovery port {} already in use ({}), skipping", DISCOVERY_PORT, e);
                return Ok(());
            }
        };
        socket.set_broadcast(true)?;
        info!(
            "ZelriaEngine NetherNet LAN Discovery bound to {} (Network ID: {:016x})",
            bind_addr, self.network_id
        );

        let mut buf = vec![0u8; 65535];
        loop {
            let (len, peer_addr) = socket.recv_from(&mut buf).await?;
            if len == 0 {
                continue;
            }
            match decode_lan_packet(&buf[..len]) {
                Some(LanPacket::Request) => {
                    let online = self.online_players.load(Ordering::Relaxed);
                    let response = encode_response(
                        self.network_id,
                        self.advertisement_id,
                        &self.config.motd_line1,
                        &self.config.motd_line2,
                        self.config.protocol_version as i32,
                        &self.config.minecraft_version,
                        2, // Adventure
                        online,
                        self.config.max_players,
                        false,
                        true,
                    );
                    let _ = socket.send_to(&response, peer_addr).await;
                    trace!(
                        "[NetherNet] Answered LAN discovery request (UDP 7551) from {}",
                        peer_addr
                    );
                }
                Some(LanPacket::Message {
                    sender_id,
                    recipient_id,
                    data,
                }) if recipient_id == self.network_id => {
                    self.handle_lan_signal(&socket, peer_addr, sender_id, data)
                        .await;
                }
                _ => {}
            }
        }
    }

    async fn handle_lan_signal(
        &self,
        socket: &Arc<UdpSocket>,
        address: SocketAddr,
        sender_id: u64,
        data: String,
    ) {
        if data == "Ping" {
            return;
        }
        let mut parts = data.splitn(3, ' ');
        let (Some(signal_type), Some(connection_id_str), Some(payload)) =
            (parts.next(), parts.next(), parts.next())
        else {
            return;
        };
        let Ok(connection_id) = connection_id_str.parse::<u64>() else {
            return;
        };
        let key = (sender_id, connection_id);

        match signal_type {
            "CONNECTREQUEST" => {
                info!(
                    "[NetherNet LAN] Accepted CONNECTREQUEST from {} (conn_id: {})",
                    address, connection_id
                );
                let (candidate_tx, candidate_rx) = mpsc::unbounded_channel();
                self.lan_candidates.lock().await.insert(key, candidate_tx);

                let state = self.state.clone();
                let socket = socket.clone();
                let candidates = self.lan_candidates.clone();
                let offer = payload.to_owned();
                let network_id = self.network_id;

                tokio::spawn(async move {
                    let signal =
                        match Box::pin(negotiate(&state, address, &offer, Some(candidate_rx))).await
                        {
                            Ok((answer, _session)) => {
                                format!("CONNECTRESPONSE {connection_id} {answer}")
                            }
                            Err(error) => {
                                warn!(
                                    "[NetherNet LAN] Negotiation with {} failed: {}",
                                    address, error
                                );
                                format!("CONNECTERROR {connection_id} 11")
                            }
                        };
                    let response = encode_message(network_id, sender_id, &signal);
                    let _ = socket.send_to(&response, address).await;
                    tokio::time::sleep(Duration::from_secs(30)).await;
                    candidates.lock().await.remove(&key);
                });
            }
            "CANDIDATEADD" => {
                let candidate =
                    serde_json::from_str(payload).unwrap_or_else(|_| RTCIceCandidateInit {
                        candidate: payload.to_owned(),
                        ..Default::default()
                    });
                if let Some(sender) = self.lan_candidates.lock().await.get(&key) {
                    let _ = sender.send(candidate);
                }
            }
            _ => {}
        }
    }
}

pub enum BedrockTransport {
    NetherNet(Arc<NetherNetSession>),
    RakNet {
        addr: SocketAddr,
        rx: tokio::sync::Mutex<mpsc::UnboundedReceiver<Vec<u8>>>,
        tx: mpsc::UnboundedSender<Vec<u8>>,
    },
}

impl BedrockTransport {
    fn address(&self) -> SocketAddr {
        match self {
            Self::NetherNet(s) => s.address(),
            Self::RakNet { addr, .. } => *addr,
        }
    }
    async fn recv(&self) -> Option<Bytes> {
        match self {
            Self::NetherNet(s) => s.recv().await,
            Self::RakNet { rx, .. } => rx.lock().await.recv().await.map(Bytes::from),
        }
    }
    async fn send(&self, data: Bytes) -> Result<(), String> {
        match self {
            Self::NetherNet(s) => s.send(data).await,
            Self::RakNet { tx, .. } => tx.send(data.to_vec()).map_err(|e| e.to_string()),
        }
    }
}

async fn send_packets(
    session: &BedrockTransport,
    packets: &[(u16, Vec<u8>)],
    compressed: bool,
) -> Result<(), String> {
    let batch = encode_batch(packets, compressed);
    session.send(Bytes::from(batch)).await
}

async fn handle_bedrock_session(session: Arc<NetherNetSession>, world_mgr: Arc<WorldManager>) {
    handle_bedrock_transport(Arc::new(BedrockTransport::NetherNet(session)), world_mgr).await;
}

pub async fn handle_bedrock_transport(session: Arc<BedrockTransport>, world_mgr: Arc<WorldManager>) {
    let peer_addr = session.address();
    let runtime_id = world_mgr.allocate_runtime_id();
    let mut compressed = false;
    let mut player_name = String::from("Player");
    let mut player_xuid = String::new();
    let mut player_uuid = Uuid::new_v4();
    let mut player_skin = PlayerSkin::default();
    let mut spawned = false;
    let mut sent_chunks: HashSet<(i32, i32)> = HashSet::new();
    let mut view_radius: i32 = 4;
    let mut last_chunk: (i32, i32) = (0, 0);

    let (tx, mut rx) = mpsc::unbounded_channel::<Vec<(u16, Vec<u8>)>>();

    loop {
        let batch_bytes = tokio::select! {
            maybe_out = rx.recv() => {
                if let Some(out_pkts) = maybe_out {
                    if let Err(e) = send_packets(&session, &out_pkts, compressed).await {
                        warn!("[Bedrock] Outgoing channel send error for '{}': {}", player_name, e);
                        break;
                    }
                }
                continue;
            }
            maybe_in = session.recv() => {
                let Some(b) = maybe_in else {
                    break;
                };
                b
            }
        };

        let packets = match decode_batch(&batch_bytes, compressed) {
            Ok(p) => p,
            Err(err) => {
                warn!(
                    "[Bedrock] Failed to decode batch ({} bytes, compressed={}) from {}: {}",
                    batch_bytes.len(),
                    compressed,
                    peer_addr,
                    err
                );
                continue;
            }
        };

        for pkt in packets {
            let packet_id = pkt.id;
            let payload = pkt.payload;
            match packet_id {
                ID_REQUEST_NETWORK_SETTINGS => {
                    let client_proto = parse_request_network_settings(&payload).unwrap_or(0);
                    info!(
                        "[Bedrock Handshake] Client requested protocol {} (Tolerant auto-negotiation active)",
                        client_proto
                    );
                    // Always respond with valid compression settings regardless of client minor protocol version
                    let net_settings = encode_network_settings(256);
                    if let Err(e) = send_packets(&session, &[net_settings], false).await {
                        warn!("[Bedrock] Failed to send CNetworkSettings: {}", e);
                        break;
                    }
                    compressed = true;
                }
                ID_LOGIN => {
                    if let Ok(sleep_msg) = std::env::var("ZELRIA_SLEEP_MSG") {
                        let final_msg = if let Ok(err_api) = std::env::var("ZELRIA_ERROR_API") {
                            std::process::Command::new("curl")
                                .args(["-s", "-m", "2", "-X", "POST", &err_api])
                                .output()
                                .ok()
                                .and_then(|o| String::from_utf8(o.stdout).ok())
                                .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
                                .and_then(|v| v.get("mc_message").and_then(|m| m.as_str()).map(|m| m.to_string()))
                                .unwrap_or(sleep_msg)
                        } else {
                            sleep_msg
                        };
                        info!("[Sleeper] Sending Bedrock Disconnect + QR to {}", peer_addr);
                        let dc = encode_disconnect(&final_msg);
                        let _ = send_packets(&session, &[dc], compressed).await;
                        tokio::time::sleep(Duration::from_millis(350)).await;
                        if let Ok(wake_url) = std::env::var("ZELRIA_WAKE_URL") {
                            if !wake_url.is_empty() {
                                let _ = std::process::Command::new("curl")
                                    .args(["-s", "-X", "POST", &wake_url])
                                    .spawn();
                            }
                        }
                        break;
                    }
                    match parse_login(&payload) {
                        Ok(info) => {
                            player_name = info.display_name.clone();
                            player_xuid = info.xuid.clone();
                            player_uuid = info.uuid;
                            player_skin = info.skin;
                            info!(
                                "[Bedrock] Player '{}' (runtime_id={}, XUID: {}, UUID: {}, skin={}x{}) logging in from {}!",
                                player_name,
                                runtime_id,
                                player_xuid,
                                player_uuid,
                                player_skin.image_width,
                                player_skin.image_height,
                                peer_addr
                            );
                        }
                        Err(e) => {
                            warn!(
                                "[Bedrock] Login parse fallback for {}: {}",
                                peer_addr, e
                            );
                        }
                    }

                    let login_success = encode_play_status(PLAY_STATUS_LOGIN_SUCCESS);
                    let packs_info = encode_resource_packs_info();
                    if let Err(e) =
                        send_packets(&session, &[login_success, packs_info], compressed).await
                    {
                        warn!("[Bedrock] Failed to send LoginSuccess/ResourcePacksInfo: {}", e);
                        break;
                    }
                }
                ID_RESOURCE_PACK_CLIENT_RESPONSE => {
                    let Some(status) = parse_resource_pack_response(&payload) else {
                        continue;
                    };
                    info!(
                        "[Bedrock] SResourcePackClientResponse (status={}) from '{}'",
                        status, player_name
                    );
                    if status == 3 {
                        let stack = encode_resource_pack_stack("1.26.60");
                        if let Err(e) = send_packets(&session, &[stack], compressed).await {
                            warn!("[Bedrock] Failed to send ResourcePackStack: {}", e);
                            break;
                        }
                    } else if status == 4 {
                        info!(
                            "[Bedrock] Sending StartGame (runtime_id={}) & world registries to '{}'...",
                            runtime_id, player_name
                        );
                        let spawn_y = (crate::protocol::world::natural_surface_height(0, 0).max(63) as f32) + 2.0;
                        let init_packets = vec![
                            encode_jigsaw_structure_data(),
                            encode_voxel_shapes(),
                            encode_start_game(
                                runtime_id,
                                0.5,
                                spawn_y,
                                0.5,
                                "1.26.60",
                                "Zelria Network",
                            ),
                            encode_biome_definition_list(),
                            encode_item_registry(),
                            encode_creative_content(),
                            encode_crafting_data(),
                            encode_set_actor_data(runtime_id),
                            encode_update_abilities(runtime_id),
                            encode_update_attributes(runtime_id),
                        ];
                        for pkt in init_packets {
                            if let Err(e) = send_packets(&session, &[pkt], compressed).await {
                                warn!("[Bedrock] Failed to send init packet: {}", e);
                                break;
                            }
                        }
                    }
                }
                ID_REQUEST_CHUNK_RADIUS => {
                    let req_radius = parse_request_chunk_radius(&payload).unwrap_or(4);
                    let radius = req_radius.clamp(3, 6);
                    view_radius = radius;
                    info!(
                        "[Bedrock] SRequestChunkRadius (req={}, clamped={}) from '{}'",
                        req_radius, radius, player_name
                    );

                    let radius_updated = encode_chunk_radius_updated(radius);
                    let publisher_update = encode_network_chunk_publisher_update(
                        0,
                        (crate::protocol::world::natural_surface_height(0, 0)) + 2,
                        0,
                        (radius as u32) * 16,
                    );
                    if let Err(e) =
                        send_packets(&session, &[radius_updated, publisher_update], compressed)
                            .await
                    {
                        warn!("[Bedrock] Failed to send ChunkRadiusUpdated: {}", e);
                        break;
                    }

                    if !spawned {
                        spawned = true;
                        for cx in -radius..=radius {
                            let mut row_packets = Vec::with_capacity((radius * 2 + 1) as usize);
                            for cz in -radius..=radius {
                                sent_chunks.insert((cx, cz));
                                row_packets.push(encode_world_chunk(cx, cz));
                            }
                            if let Err(e) = send_packets(&session, &row_packets, compressed).await {
                                warn!("[Bedrock] Failed to send world chunks: {}", e);
                                break;
                            }
                        }

                        let spawn_status = encode_play_status(PLAY_STATUS_PLAYER_SPAWN);
                        let welcome_msg = encode_system_message(&format!(
                            "§a{} がサーバーに参加しました！ §7(/gamemode, /tp, /setblock, /spawn, /help)",
                            player_name
                        ));
                        if let Err(e) =
                            send_packets(&session, &[spawn_status, welcome_msg], compressed).await
                        {
                            warn!("[Bedrock] Failed to send PlayerSpawn: {}", e);
                            break;
                        }

                        let connected_player = ConnectedPlayer {
                            runtime_id,
                            uuid: player_uuid,
                            name: player_name.clone(),
                            xuid: player_xuid.clone(),
                            skin: player_skin.clone(),
                            x: 0.5,
                            y: (crate::protocol::world::natural_surface_height(0, 0).max(63) as f32) + 2.0 + 1.62,
                            z: 0.5,
                            pitch: 0.0,
                            yaw: 0.0,
                            head_yaw: 0.0,
                            gamemode: GameMode::Survival,
                            is_op: true,
                            health: 20.0,
                            hunger: 20.0,
                            last_safe_y: (crate::protocol::world::natural_surface_height(0, 0).max(63) as f32) + 2.0 + 1.62,
                            inventory: [None; 36],
                            selected_slot: 0,
                            tx: tx.clone(),
                        };
                        world_mgr.register_player(connected_player).await;

                        info!(
                            "[Zelria] Player '{}' (runtime_id={}) spawned in Overworld!",
                            player_name, runtime_id
                        );
                    }
                }
                ID_SET_LOCAL_PLAYER_AS_INITIALIZED => {
                    info!(
                        "[Zelria] Player '{}' finished client initialization!",
                        player_name
                    );
                }
                ID_PACKET_VIOLATION_WARNING => {
                    if let Some((v_type, sev, pkt_id, ctx)) =
                        parse_packet_violation_warning(&payload)
                    {
                        warn!(
                            "[Bedrock Violation] Player '{}' reported packet violation: packet_id={}, type={}, severity={}, context='{}'",
                            player_name, pkt_id, v_type, sev, ctx
                        );
                    } else {
                        warn!(
                            "[Bedrock Violation] Player '{}' sent raw violation ({} bytes)",
                            player_name,
                            payload.len()
                        );
                    }
                }
                ID_TEXT => {
                    if let Some(chat_msg) = parse_text(&payload) {
                        world_mgr.handle_chat_or_command(runtime_id, &chat_msg).await;
                    }
                }
                ID_PLAYER_AUTH_INPUT => {
                    if spawned
                        && let Some(input_tick) = parse_player_auth_input(&payload)
                    {
                        let cx = (input_tick.x / 16.0).floor() as i32;
                        let cz = (input_tick.z / 16.0).floor() as i32;
                        if (cx, cz) != last_chunk {
                            last_chunk = (cx, cz);
                            let r = view_radius;
                            let publisher = encode_network_chunk_publisher_update(
                                input_tick.x.floor() as i32,
                                input_tick.y.floor() as i32,
                                input_tick.z.floor() as i32,
                                (r as u32) * 16,
                            );
                            let _ = send_packets(&session, &[publisher], compressed).await;
                            sent_chunks.retain(|&(x, z)| (x - cx).abs() <= r + 1 && (z - cz).abs() <= r + 1);
                            for dx in -r..=r {
                                let mut row = Vec::new();
                                for dz in -r..=r {
                                    let key = (cx + dx, cz + dz);
                                    if sent_chunks.insert(key) {
                                        row.push(encode_world_chunk(key.0, key.1));
                                    }
                                }
                                if !row.is_empty() {
                                    let _ = send_packets(&session, &row, compressed).await;
                                }
                            }
                        }
                        world_mgr.handle_player_input(runtime_id, input_tick).await;
                    }
                }
                ID_INTERACT => {
                    if let Some((action, target_id)) = parse_interact(&payload) {
                        if matches!(action, 4 | 5 | 6) {
                            world_mgr
                                .handle_entity_interaction(runtime_id, target_id, false)
                                .await;
                        }
                    }
                }
                ID_INVENTORY_TRANSACTION => {
                    if let Some(tx_data) = parse_inventory_transaction(&payload) {
                        match tx_data {
                            ParsedInventoryTransaction::UseItem { block_pos } => {
                                world_mgr.handle_block_placement(runtime_id, block_pos).await;
                            }
                            ParsedInventoryTransaction::UseItemOnEntity {
                                target_runtime_id,
                                is_attack,
                            } => {
                                world_mgr
                                    .handle_entity_interaction(
                                        runtime_id,
                                        target_runtime_id,
                                        is_attack,
                                    )
                                    .await;
                            }
                        }
                    }
                }
                ID_MOB_EQUIPMENT => {
                    if let Some(slot) = parse_mob_equipment(&payload) {
                        world_mgr.set_selected_slot(runtime_id, slot).await;
                    }
                }
                ID_PLAYER_ACTION => {
                    if let Some((action, (bx, by, bz))) = parse_player_action(&payload) {
                        if action == 0 {
                            // StartDestroyBlock -> block crack animation
                            world_mgr
                                .broadcast_packets(
                                    vec![encode_level_event(3600, bx as f32, by as f32, bz as f32, 1600)],
                                    None,
                                )
                                .await;
                        } else if action == 1 {
                            // AbortDestroyBlock -> stop crack animation
                            world_mgr
                                .broadcast_packets(
                                    vec![encode_level_event(3601, bx as f32, by as f32, bz as f32, 0)],
                                    None,
                                )
                                .await;
                        } else if matches!(action, 2 | 14 | 26) {
                            let fake_tick = PlayerInputTick {
                                pitch: 0.0,
                                yaw: 0.0,
                                x: bx as f32,
                                y: (by as f32) + 1.62,
                                z: bz as f32,
                                head_yaw: 0.0,
                                start_using_item: false,
                                punched_blocks: vec![(bx, by, bz)],
                                placed_blocks: Vec::new(),
                                break_starts: Vec::new(),
                                break_aborts: Vec::new(),
                            };
                            world_mgr.handle_player_input(runtime_id, fake_tick).await;
                        }
                    }
                }
                _ => {
                    debug!(
                        "[Bedrock] Unhandled packet ID {} ({} bytes) from '{}'",
                        packet_id,
                        payload.len(),
                        player_name
                    );
                }
            }
        }
    }

    if spawned {
        world_mgr.unregister_player(runtime_id).await;
    }
}

enum LanPacket {
    Request,
    Message {
        sender_id: u64,
        recipient_id: u64,
        data: String,
    },
}

fn decode_lan_packet(data: &[u8]) -> Option<LanPacket> {
    let encrypted = data.get(CHECKSUM_SIZE..)?;
    if encrypted.is_empty() || encrypted.len() % 16 != 0 {
        return None;
    }

    let mut payload = encrypted.to_vec();
    decrypt(&mut payload);
    let padding = usize::from(*payload.last()?);
    if padding == 0
        || padding > 16
        || payload.len() < padding
        || payload[payload.len() - padding..]
            .iter()
            .any(|&b| usize::from(b) != padding)
    {
        return None;
    }
    payload.truncate(payload.len() - padding);

    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(KEY.as_slice()).ok()?;
    mac.update(&payload);
    mac.verify_slice(data.get(..CHECKSUM_SIZE)?).ok()?;

    if payload.len() < 20 {
        return None;
    }
    let declared_length = usize::from(u16::from_le_bytes(payload.get(..2)?.try_into().ok()?));
    if ![payload.len(), payload.len() - 2].contains(&declared_length)
        || payload.get(12..20)? != [0; 8]
    {
        return None;
    }
    let packet_id = u16::from_le_bytes(payload.get(2..4)?.try_into().ok()?);
    let sender_id = u64::from_le_bytes(payload.get(4..12)?.try_into().ok()?);
    let body = payload.get(20..)?;
    match packet_id {
        REQUEST_PACKET if body.is_empty() => Some(LanPacket::Request),
        MESSAGE_PACKET => {
            let recipient_id = u64::from_le_bytes(body.get(..8)?.try_into().ok()?);
            let length = u32::from_le_bytes(body.get(8..12)?.try_into().ok()?) as usize;
            let data = body.get(12..12usize.checked_add(length)?)?;
            if body.len() != 12 + length {
                return None;
            }
            Some(LanPacket::Message {
                sender_id,
                recipient_id,
                data: String::from_utf8(data.to_vec()).ok()?,
            })
        }
        _ => None,
    }
}

fn write_varuint(buf: &mut Vec<u8>, mut val: u32) {
    loop {
        let mut byte = (val & 0x7f) as u8;
        val >>= 7;
        if val != 0 {
            byte |= 0x80;
        }
        buf.push(byte);
        if val == 0 {
            break;
        }
    }
}

fn write_varint(buf: &mut Vec<u8>, val: i32) {
    let zigzag = ((val << 1) ^ (val >> 31)) as u32;
    write_varuint(buf, zigzag);
}

fn push_string(buf: &mut Vec<u8>, s: &str) {
    write_varuint(buf, s.len() as u32);
    buf.extend_from_slice(s.as_bytes());
}

#[allow(clippy::too_many_arguments)]
fn encode_response(
    network_id: u64,
    advertisement_id: u64,
    server_name: &str,
    level_name: &str,
    protocol_version: i32,
    mc_version: &str,
    game_mode: u8,
    player_count: u32,
    max_player_count: u32,
    hardcore: bool,
    accepts_self_signed: bool,
) -> Vec<u8> {
    let mut server_data = vec![SERVER_DATA_VERSION];
    push_string(&mut server_data, server_name);
    write_varint(&mut server_data, protocol_version);
    push_string(&mut server_data, mc_version);
    push_string(&mut server_data, level_name);
    write_varint(&mut server_data, player_count as i32);
    write_varint(&mut server_data, max_player_count as i32);
    write_varint(&mut server_data, game_mode as i32);
    server_data.extend_from_slice(&[0, u8::from(hardcore), 1, u8::from(accepts_self_signed)]);
    push_string(&mut server_data, &format!("{advertisement_id:016x}"));
    write_varint(&mut server_data, 4);

    let application_data = hex::encode(server_data);
    let application_length = application_data.len() as u32;
    let mut body = Vec::with_capacity(4 + application_data.len());
    body.extend_from_slice(&application_length.to_le_bytes());
    body.extend_from_slice(application_data.as_bytes());

    encode_packet(RESPONSE_PACKET, network_id, &body)
}

fn encode_message(network_id: u64, recipient_id: u64, data: &str) -> Vec<u8> {
    let length = data.len() as u32;
    let mut body = Vec::with_capacity(8 + 4 + data.len());
    body.extend_from_slice(&recipient_id.to_le_bytes());
    body.extend_from_slice(&length.to_le_bytes());
    body.extend_from_slice(data.as_bytes());
    encode_packet(MESSAGE_PACKET, network_id, &body)
}

fn encode_packet(packet_id: u16, network_id: u64, body: &[u8]) -> Vec<u8> {
    let packet_length = (2 + HEADER_SIZE + body.len()) as u16;
    let mut payload = Vec::with_capacity((packet_length as usize) + 16);
    payload.extend_from_slice(&packet_length.to_le_bytes());
    payload.extend_from_slice(&packet_id.to_le_bytes());
    payload.extend_from_slice(&network_id.to_le_bytes());
    payload.extend_from_slice(&[0u8; 8]);
    payload.extend_from_slice(body);

    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(KEY.as_slice()).unwrap();
    mac.update(&payload);
    let checksum = mac.finalize().into_bytes();

    let padding = 16 - (payload.len() % 16);
    payload.resize(payload.len() + padding, padding as u8);
    encrypt(&mut payload);

    let mut response = Vec::with_capacity(CHECKSUM_SIZE + payload.len());
    response.extend_from_slice(&checksum);
    response.extend_from_slice(&payload);
    response
}

fn encrypt(data: &mut [u8]) {
    let cipher = Aes256::new(GenericArray::from_slice(&*KEY));
    for chunk in data.chunks_exact_mut(16) {
        cipher.encrypt_block(GenericArray::from_mut_slice(chunk));
    }
}

fn decrypt(data: &mut [u8]) {
    let cipher = Aes256::new(GenericArray::from_slice(&*KEY));
    for chunk in data.chunks_exact_mut(16) {
        cipher.decrypt_block(GenericArray::from_mut_slice(chunk));
    }
}
