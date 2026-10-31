pub mod packet;
pub mod session;

use bytes::Buf;
use rand::Rng;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tokio::net::UdpSocket;
use tokio::sync::RwLock;
use tracing::{debug, info, warn};

use crate::config::ServerConfig;
use crate::raknet::packet::*;
use crate::raknet::session::{decode_frameset, RakNetSession};

pub struct RakNetServer {
    config: ServerConfig,
    server_guid: u64,
    sessions: Arc<RwLock<HashMap<SocketAddr, RakNetSession>>>,
    start_time: Instant,
}

impl RakNetServer {
    pub fn new(config: ServerConfig) -> Self {
        // Ensure server_guid fits within positive signed 64-bit integer (i64::MAX)
        // because Bedrock C++ client parses the MOTD server_guid using signed 64-bit stoll.
        let server_guid: u64 = rand::thread_rng().r#gen::<u64>() & 0x7FFF_FFFF_FFFF_FFFF;
        Self {
            config,
            server_guid,
            sessions: Arc::new(RwLock::new(HashMap::new())),
            start_time: Instant::now(),
        }
    }

    fn current_millis(&self) -> i64 {
        self.start_time.elapsed().as_millis() as i64
    }

    pub async fn build_motd_string(&self) -> String {
        let online_count = {
            let sessions = self.sessions.read().await;
            sessions.values().filter(|s| s.connected).count()
        };

        // Format: MCPE;motd1;protocol;version;online;max;guid;motd2;gamemode;1;portv4;portv6;0;
        format!(
            "MCPE;{};{};{};{};{};{};{};{};1;{};{};0;",
            self.config.motd_line1,
            self.config.protocol_version,
            self.config.minecraft_version,
            online_count,
            self.config.max_players,
            self.server_guid,
            self.config.motd_line2,
            self.config.default_gamemode,
            self.config.port,
            self.config.port + 1
        )
    }

    pub async fn run(&self) -> std::io::Result<()> {
        let bind_addr = format!("{}:{}", self.config.bind_address, self.config.port);
        let socket = UdpSocket::bind(&bind_addr).await?;
        info!(
            "ZelriaEngine RakNet UDP listener bound to {} (Server GUID: {:016x})",
            bind_addr, self.server_guid
        );
        info!(
            "Server Name: {} | MOTD: {} / {}",
            self.config.server_name, self.config.motd_line1, self.config.motd_line2
        );

        let mut buf = vec![0u8; 4096];

        loop {
            let (len, peer_addr) = socket.recv_from(&mut buf).await?;
            if len == 0 {
                continue;
            }
            let data = &buf[..len];
            self.handle_datagram(&socket, peer_addr, data).await;
        }
    }

    async fn handle_datagram(&self, socket: &UdpSocket, peer_addr: SocketAddr, data: &[u8]) {
        let packet_id = data[0];

        match packet_id {
            ID_UNCONNECTED_PING | ID_UNCONNECTED_PING_OPEN_CONNECTIONS => {
                if data.len() < 25 {
                    return;
                }
                let mut reader = &data[1..];
                let ping_time = reader.get_i64();
                let motd = self.build_motd_string().await;
                let pong = build_unconnected_pong(ping_time, self.server_guid, &motd);
                let _ = socket.send_to(&pong, peer_addr).await;
                info!("[RakNet] Answered UnconnectedPing (0x{:02x}) from {}", packet_id, peer_addr);
            }
            ID_OPEN_CONNECTION_REQUEST_1 => {
                if data.len() < 18 {
                    return;
                }
                let protocol_ver = data[17];
                if protocol_ver != RAKNET_PROTOCOL_VERSION {
                    warn!(
                        "Client {} uses RakNet protocol {}, expected {}",
                        peer_addr, protocol_ver, RAKNET_PROTOCOL_VERSION
                    );
                }
                // Negotiate MTU based on datagram size + UDP/IP overhead (28 bytes)
                let mtu_size = (data.len() + 28).clamp(576, 1492) as u16;
                let reply = build_open_connection_reply_1(self.server_guid, mtu_size);
                let _ = socket.send_to(&reply, peer_addr).await;
                info!(
                    "[RakNet] OpenConnectionRequest1 from {} (MTU: {})",
                    peer_addr, mtu_size
                );
            }
            ID_OPEN_CONNECTION_REQUEST_2 => {
                if data.len() < 26 {
                    return;
                }
                // Parse MTU & Client GUID from the tail of OpenConnectionRequest2
                let tail = &data[data.len() - 10..];
                let mut reader = tail;
                let mtu_size = reader.get_u16();
                let client_guid = reader.get_u64();

                {
                    let mut sessions = self.sessions.write().await;
                    sessions.insert(
                        peer_addr,
                        RakNetSession::new(peer_addr, client_guid, mtu_size),
                    );
                }

                let reply = build_open_connection_reply_2(self.server_guid, peer_addr, mtu_size);
                let _ = socket.send_to(&reply, peer_addr).await;
                info!(
                    "[RakNet] OpenConnectionRequest2 from {} (GUID: {:016x}, MTU: {})",
                    peer_addr, client_guid, mtu_size
                );
            }
            ID_FRAME_SET_MIN..=ID_FRAME_SET_MAX => {
                if let Some((seq_num, frames)) = decode_frameset(data) {
                    // Always send RakNet ACK for received FrameSet sequence number
                    let ack = build_ack(seq_num);
                    let _ = socket.send_to(&ack, peer_addr).await;

                    for frame in frames {
                        self.handle_inner_frame(socket, peer_addr, &frame.payload)
                            .await;
                    }
                }
            }
            ID_ACK | ID_NACK => {
                // Client acknowledged our FrameSet
            }
            _ => {
                debug!(
                    "Unhandled RakNet datagram 0x{:02x} ({} bytes) from {}",
                    packet_id,
                    data.len(),
                    peer_addr
                );
            }
        }
    }

    async fn handle_inner_frame(
        &self,
        socket: &UdpSocket,
        peer_addr: SocketAddr,
        payload: &[u8],
    ) {
        if payload.is_empty() {
            return;
        }
        let inner_id = payload[0];
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as i64;

        match inner_id {
            ID_CONNECTION_REQUEST => {
                if payload.len() < 17 {
                    return;
                }
                let mut reader = &payload[1..];
                let _client_guid = reader.get_u64();
                let request_time = reader.get_i64();

                let accepted =
                    build_connection_request_accepted(peer_addr, request_time, self.current_millis());

                let mut sessions = self.sessions.write().await;
                if let Some(session) = sessions.get_mut(&peer_addr) {
                    session.last_seen = Instant::now();
                    let frameset = session.build_reliable_ordered_frameset(&accepted);
                    let _ = socket.send_to(&frameset, peer_addr).await;
                    info!("[RakNet] Sent ConnectionRequestAccepted to {}", peer_addr);
                }
            }
            ID_NEW_INCOMING_CONNECTION => {
                let mut sessions = self.sessions.write().await;
                if let Some(session) = sessions.get_mut(&peer_addr) {
                    session.connected = true;
                    session.last_seen = Instant::now();
                    info!(
                        "[RakNet] Handshake complete! Client {} connected to Zelria!",
                        peer_addr
                    );
                }
            }
            ID_CONNECTED_PING => {
                if payload.len() < 9 {
                    return;
                }
                let mut reader = &payload[1..];
                let ping_time = reader.get_i64();
                let pong = build_connected_pong(ping_time, now_ms);

                let mut sessions = self.sessions.write().await;
                if let Some(session) = sessions.get_mut(&peer_addr) {
                    session.last_seen = Instant::now();
                    let frameset = session.build_reliable_ordered_frameset(&pong);
                    let _ = socket.send_to(&frameset, peer_addr).await;
                }
            }
            ID_DISCONNECTION_NOTIFICATION => {
                let mut sessions = self.sessions.write().await;
                sessions.remove(&peer_addr);
                info!("[RakNet] Client {} disconnected.", peer_addr);
            }
            ID_GAME_PACKET => {
                info!(
                    "[Bedrock] Received 0xFE Game Packet Batch ({} bytes) from {}",
                    payload.len(),
                    peer_addr
                );
            }
            _ => {
                debug!(
                    "[RakNet] Inner frame 0x{:02x} ({} bytes) from {}",
                    inner_id,
                    payload.len(),
                    peer_addr
                );
            }
        }
    }
}
