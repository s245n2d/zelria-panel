pub mod packet;
pub mod session;

use bytes::{Buf, Bytes};
use rand::Rng;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tokio::net::UdpSocket;
use tokio::sync::{Mutex, RwLock, mpsc};
use tracing::{debug, info, trace, warn};

use crate::config::ServerConfig;
use crate::nethernet::ice_router::IceSocket;
use crate::raknet::packet::*;
use crate::raknet::session::{RakNetSession, decode_frameset};

pub struct RakNetServer {
    config: ServerConfig,
    server_guid: u64,
    socket: Arc<UdpSocket>,
    ice_packets: mpsc::Sender<(Bytes, SocketAddr)>,
    sessions: Arc<RwLock<HashMap<SocketAddr, RakNetSession>>>,
    bedrock_txs: Arc<RwLock<HashMap<SocketAddr, mpsc::UnboundedSender<Vec<u8>>>>>,
    world_mgr: Arc<crate::game::WorldManager>,
    online_players: Arc<AtomicU32>,
    start_time: Instant,
}

impl RakNetServer {
    pub async fn bind(
        config: ServerConfig,
        online_players: Arc<AtomicU32>,
        world_mgr: Arc<crate::game::WorldManager>,
    ) -> std::io::Result<(Self, IceSocket)> {
        let server_guid: u64 = rand::thread_rng().r#gen::<u64>() & 0x7FFF_FFFF_FFFF_FFFF;
        let bind_addr = format!("{}:{}", config.bind_address, config.port);
        let socket = Arc::new(UdpSocket::bind(&bind_addr).await?);
        let (ice_packets, packets) = mpsc::channel(4096);

        info!(
            "ZelriaEngine RakNet/ICE UDP listener bound to {} (Server GUID: {:016x})",
            bind_addr, server_guid
        );
        info!(
            "Server Name: {} | MOTD: {} / {}",
            config.server_name, config.motd_line1, config.motd_line2
        );

        Ok((
            Self {
                config,
                server_guid,
                socket: socket.clone(),
                ice_packets,
                sessions: Arc::new(RwLock::new(HashMap::new())),
                bedrock_txs: Arc::new(RwLock::new(HashMap::new())),
                world_mgr,
                online_players,
                start_time: Instant::now(),
            },
            IceSocket {
                socket,
                packets: Mutex::new(packets),
            },
        ))
    }

    fn current_millis(&self) -> i64 {
        self.start_time.elapsed().as_millis() as i64
    }

    pub async fn build_motd_string(&self) -> String {
        let online_count = self.online_players.load(Ordering::Relaxed);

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
        let mut buf = vec![0u8; 65535];

        loop {
            let (len, peer_addr) = self.socket.recv_from(&mut buf).await?;
            if len == 0 {
                continue;
            }
            let data = &buf[..len];
            self.handle_datagram(&self.socket, peer_addr, data).await;
        }
    }

    async fn handle_datagram(&self, socket: &UdpSocket, peer_addr: SocketAddr, data: &[u8]) {
        // 1. Check if this is a RakNet UnconnectedPing (0x01 or 0x02) with magic
        if matches!(
            data.first(),
            Some(&ID_UNCONNECTED_PING | &ID_UNCONNECTED_PING_OPEN_CONNECTIONS)
        ) && data.get(9..25) == Some(RAKNET_MAGIC.as_slice())
        {
            let mut reader = &data[1..];
            let ping_time = reader.get_i64();
            let motd = self.build_motd_string().await;
            let pong = build_unconnected_pong(ping_time, self.server_guid, &motd);
            let _ = socket.send_to(&pong, peer_addr).await;
            trace!(
                "[RakNet] Answered UnconnectedPing (0x{:02x}) from {}",
                data[0],
                peer_addr
            );
            return;
        }

        // 2. Check if this is a WebRTC / ICE / STUN / DTLS datagram
        // STUN has magic cookie [0x21, 0x12, 0xa4, 0x42] at bytes 4..8, or first byte 0..3.
        // DTLS records start with content_type 20..=63.
        let is_ice_or_dtls = (data.len() >= 20 && data.get(4..8) == Some(&[0x21, 0x12, 0xa4, 0x42]))
            || matches!(data.first(), Some(0..=3 | 20..=63));

        if is_ice_or_dtls {
            let _ = self
                .ice_packets
                .try_send((Bytes::copy_from_slice(data), peer_addr));
            return;
        }

        // 3. Check if this is RakNet OpenConnectionRequest1/2 with magic
        let packet_id = data[0];
        match packet_id {
            ID_OPEN_CONNECTION_REQUEST_1
                if data.get(1..17) == Some(RAKNET_MAGIC.as_slice()) && data.len() >= 18 =>
            {
                let protocol_ver = data[17];
                if protocol_ver != RAKNET_PROTOCOL_VERSION {
                    warn!(
                        "Client {} uses RakNet protocol {}, expected {}",
                        peer_addr, protocol_ver, RAKNET_PROTOCOL_VERSION
                    );
                }
                let mtu_size = (data.len() + 28).clamp(576, 1492) as u16;
                let reply = build_open_connection_reply_1(self.server_guid, mtu_size);
                let _ = socket.send_to(&reply, peer_addr).await;
                info!(
                    "[RakNet] OpenConnectionRequest1 from {} (MTU: {})",
                    peer_addr, mtu_size
                );
            }
            ID_OPEN_CONNECTION_REQUEST_2
                if data.get(1..17) == Some(RAKNET_MAGIC.as_slice()) && data.len() >= 26 =>
            {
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
                let has_raknet_session = self.sessions.read().await.contains_key(&peer_addr);
                if has_raknet_session {
                    if let Some((seq_num, frames)) = decode_frameset(data) {
                        let ack = build_ack(seq_num);
                        let _ = socket.send_to(&ack, peer_addr).await;

                        for frame in frames {
                            self.handle_inner_frame(socket, peer_addr, &frame.payload)
                                .await;
                        }
                    }
                } else {
                    let _ = self
                        .ice_packets
                        .try_send((Bytes::copy_from_slice(data), peer_addr));
                }
            }
            ID_ACK | ID_NACK => {
                let has_raknet_session = self.sessions.read().await.contains_key(&peer_addr);
                if !has_raknet_session {
                    let _ = self
                        .ice_packets
                        .try_send((Bytes::copy_from_slice(data), peer_addr));
                }
            }
            _ => {
                // Forward any other non-RakNet UDP datagram to the ICE router
                let _ = self
                    .ice_packets
                    .try_send((Bytes::copy_from_slice(data), peer_addr));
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

                let accepted = build_connection_request_accepted(
                    peer_addr,
                    request_time,
                    self.current_millis(),
                );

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
                self.sessions.write().await.remove(&peer_addr);
                self.bedrock_txs.write().await.remove(&peer_addr);
                info!("[RakNet] Client {} disconnected.", peer_addr);
            }
            ID_GAME_PACKET => {
                let tx = {
                    let existing = self.bedrock_txs.read().await.get(&peer_addr).cloned();
                    if let Some(tx) = existing {
                        tx
                    } else {
                        let (in_tx, in_rx) = mpsc::unbounded_channel::<Vec<u8>>();
                        let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Vec<u8>>();
                        let transport = Arc::new(crate::nethernet::BedrockTransport::RakNet {
                            addr: peer_addr,
                            rx: tokio::sync::Mutex::new(in_rx),
                            tx: out_tx,
                        });
                        let wm = self.world_mgr.clone();
                        tokio::spawn(async move {
                            crate::nethernet::handle_bedrock_transport(transport, wm).await;
                        });
                        let sessions = self.sessions.clone();
                        let sock = self.socket.clone();
                        tokio::spawn(async move {
                            while let Some(batch) = out_rx.recv().await {
                                let mut full = Vec::with_capacity(1 + batch.len());
                                full.push(ID_GAME_PACKET);
                                full.extend_from_slice(&batch);
                                let frame = {
                                    let mut guard = sessions.write().await;
                                    guard.get_mut(&peer_addr).map(|s| s.build_reliable_ordered_frameset(&full))
                                };
                                if let Some(pkt) = frame {
                                    let _ = sock.send_to(&pkt, peer_addr).await;
                                } else {
                                    break;
                                }
                            }
                        });
                        self.bedrock_txs.write().await.insert(peer_addr, in_tx.clone());
                        in_tx
                    }
                };
                let _ = tx.send(payload.to_vec());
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
