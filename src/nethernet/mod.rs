use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit, generic_array::GenericArray};
use aes::Aes256;
use hmac::{Hmac, Mac};
use rand::Rng;
use sha2::{Digest, Sha256};
use std::sync::LazyLock;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UdpSocket};
use tracing::info;

use crate::config::ServerConfig;

pub const DISCOVERY_PORT: u16 = 7551;
const CHECKSUM_SIZE: usize = 32;
const HEADER_SIZE: usize = 18;
const REQUEST_PACKET: u16 = 0;
const RESPONSE_PACKET: u16 = 1;
const SERVER_DATA_VERSION: u8 = 7;

static KEY: LazyLock<[u8; 32]> = LazyLock::new(|| {
    let mut hasher = Sha256::new();
    hasher.update(0xdeadbeef_u64.to_le_bytes());
    hasher.finalize().into()
});

pub struct NetherNetDiscoveryServer {
    config: ServerConfig,
    network_id: u64,
    advertisement_id: u64,
}

impl NetherNetDiscoveryServer {
    pub fn new(config: ServerConfig) -> Self {
        let mut rng = rand::thread_rng();
        Self {
            config,
            network_id: rng.r#gen(),
            advertisement_id: rng.r#gen(),
        }
    }

    pub async fn run(&self) -> std::io::Result<()> {
        tokio::try_join!(self.run_udp_discovery(), self.run_http_signaling())?;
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
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let Ok(n) = stream.read(&mut buf).await else {
                    return;
                };
                if n == 0 {
                    return;
                }
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                info!(
                    "[NetherNet HTTP] Request from {}: {}",
                    peer_addr, first_line
                );

                if first_line.starts_with("GET /v1/join") {
                    let body = format!(
                        r#"{{"name":"{}","protocol":{},"version":"{}","level":"{}","players":0,"maxPlayers":{},"gameType":2}}"#,
                        cfg.motd_line1,
                        cfg.protocol_version,
                        cfg.minecraft_version,
                        cfg.motd_line2,
                        cfg.max_players
                    );
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                } else {
                    let body = "NetherNet SDP negotiation pending implementation";
                    let resp = format!(
                        "HTTP/1.1 400 Bad Request\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                }
            });
        }
    }

    async fn run_udp_discovery(&self) -> std::io::Result<()> {
        let bind_addr = format!("{}:{}", self.config.bind_address, DISCOVERY_PORT);
        let socket = UdpSocket::bind(&bind_addr).await?;
        socket.set_broadcast(true)?;
        info!(
            "ZelriaEngine NetherNet LAN Discovery bound to {} (Network ID: {:016x})",
            bind_addr, self.network_id
        );

        let mut buf = vec![0u8; 2048];
        loop {
            let (len, peer_addr) = socket.recv_from(&mut buf).await?;
            if len == 0 {
                continue;
            }
            if is_discovery_request(&buf[..len]) {
                let response = encode_response(
                    self.network_id,
                    self.advertisement_id,
                    &self.config.motd_line1,
                    &self.config.motd_line2,
                    self.config.protocol_version as i32,
                    &self.config.minecraft_version,
                    2, // Adventure
                    0, // Online players
                    self.config.max_players,
                    false,
                    true,
                );
                let _ = socket.send_to(&response, peer_addr).await;
                info!("[NetherNet] Answered LAN discovery request (UDP 7551) from {}", peer_addr);
            }
        }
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

fn is_discovery_request(data: &[u8]) -> bool {
    if data.len() <= CHECKSUM_SIZE {
        return false;
    }
    let encrypted = &data[CHECKSUM_SIZE..];
    if encrypted.is_empty() || encrypted.len() % 16 != 0 {
        return false;
    }
    let mut payload = encrypted.to_vec();
    decrypt(&mut payload);
    let padding = *payload.last().unwrap() as usize;
    if padding == 0 || padding > 16 || payload.len() < padding {
        return false;
    }
    if payload[payload.len() - padding..]
        .iter()
        .any(|&b| (b as usize) != padding)
    {
        return false;
    }
    payload.truncate(payload.len() - padding);

    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(KEY.as_slice()).unwrap();
    mac.update(&payload);
    if mac.verify_slice(&data[..CHECKSUM_SIZE]).is_err() {
        return false;
    }
    if payload.len() < 20 {
        return false;
    }
    let packet_id = u16::from_le_bytes([payload[2], payload[3]]);
    packet_id == REQUEST_PACKET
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
