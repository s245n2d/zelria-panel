use bytes::{Buf, BufMut, BytesMut};
use std::net::{IpAddr, SocketAddr};

/// Standard RakNet Offline Message Magic bytes
pub const RAKNET_MAGIC: [u8; 16] = [
    0x00, 0xff, 0xff, 0x00, 0xfe, 0xfe, 0xfe, 0xfe,
    0xfd, 0xfd, 0xfd, 0xfd, 0x12, 0x34, 0x56, 0x78,
];

// RakNet Packet IDs
pub const ID_CONNECTED_PING: u8 = 0x00;
pub const ID_UNCONNECTED_PING: u8 = 0x01;
pub const ID_UNCONNECTED_PING_OPEN_CONNECTIONS: u8 = 0x02;
pub const ID_CONNECTED_PONG: u8 = 0x03;
pub const ID_OPEN_CONNECTION_REQUEST_1: u8 = 0x05;
pub const ID_OPEN_CONNECTION_REPLY_1: u8 = 0x06;
pub const ID_OPEN_CONNECTION_REQUEST_2: u8 = 0x07;
pub const ID_OPEN_CONNECTION_REPLY_2: u8 = 0x08;
pub const ID_CONNECTION_REQUEST: u8 = 0x09;
pub const ID_CONNECTION_REQUEST_ACCEPTED: u8 = 0x10;
pub const ID_NEW_INCOMING_CONNECTION: u8 = 0x13;
pub const ID_DISCONNECTION_NOTIFICATION: u8 = 0x15;
pub const ID_INCOMPATIBLE_PROTOCOL_VERSION: u8 = 0x19;
pub const ID_UNCONNECTED_PONG: u8 = 0x1c;
pub const ID_FRAME_SET_MIN: u8 = 0x80;
pub const ID_FRAME_SET_MAX: u8 = 0x8d;
pub const ID_NACK: u8 = 0xa0;
pub const ID_ACK: u8 = 0xc0;
pub const ID_GAME_PACKET: u8 = 0xfe;

pub const RAKNET_PROTOCOL_VERSION: u8 = 11;

pub fn write_u24_le(buf: &mut BytesMut, val: u32) {
    buf.put_u8((val & 0xff) as u8);
    buf.put_u8(((val >> 8) & 0xff) as u8);
    buf.put_u8(((val >> 16) & 0xff) as u8);
}

pub fn read_u24_le(buf: &mut &[u8]) -> Option<u32> {
    if buf.len() < 3 {
        return None;
    }
    let b0 = buf.get_u8() as u32;
    let b1 = buf.get_u8() as u32;
    let b2 = buf.get_u8() as u32;
    Some(b0 | (b1 << 8) | (b2 << 16))
}

pub fn write_address(buf: &mut BytesMut, addr: SocketAddr) {
    match addr.ip() {
        IpAddr::V4(ipv4) => {
            buf.put_u8(4);
            for b in ipv4.octets() {
                buf.put_u8(!b);
            }
            buf.put_u16(addr.port());
        }
        IpAddr::V6(ipv6) => {
            buf.put_u8(6);
            buf.put_u16_le(23); // AF_INET6
            buf.put_u16(addr.port());
            buf.put_u32(0); // Flow info
            buf.put_slice(&ipv6.octets());
            buf.put_u32(0); // Scope ID
        }
    }
}

pub fn build_unconnected_pong(
    ping_time: i64,
    server_guid: u64,
    motd_payload: &str,
) -> BytesMut {
    let payload_bytes = motd_payload.as_bytes();
    let mut buf = BytesMut::with_capacity(35 + payload_bytes.len());
    buf.put_u8(ID_UNCONNECTED_PONG);
    buf.put_i64(ping_time);
    buf.put_u64(server_guid);
    buf.put_slice(&RAKNET_MAGIC);
    buf.put_u16(payload_bytes.len() as u16);
    buf.put_slice(payload_bytes);
    buf
}

pub fn build_open_connection_reply_1(server_guid: u64, mtu_size: u16) -> BytesMut {
    let mut buf = BytesMut::with_capacity(28);
    buf.put_u8(ID_OPEN_CONNECTION_REPLY_1);
    buf.put_slice(&RAKNET_MAGIC);
    buf.put_u64(server_guid);
    buf.put_u8(0); // Use security = false
    buf.put_u16(mtu_size);
    buf
}

pub fn build_open_connection_reply_2(
    server_guid: u64,
    client_addr: SocketAddr,
    mtu_size: u16,
) -> BytesMut {
    let mut buf = BytesMut::with_capacity(35);
    buf.put_u8(ID_OPEN_CONNECTION_REPLY_2);
    buf.put_slice(&RAKNET_MAGIC);
    buf.put_u64(server_guid);
    write_address(&mut buf, client_addr);
    buf.put_u16(mtu_size);
    buf.put_u8(0); // Encryption enabled = false
    buf
}

pub fn build_ack(seq_num: u32) -> BytesMut {
    let mut buf = BytesMut::with_capacity(7);
    buf.put_u8(ID_ACK);
    buf.put_u16(1); // 1 record
    buf.put_u8(1); // Single sequence number (not range)
    write_u24_le(&mut buf, seq_num);
    buf
}

pub fn build_connection_request_accepted(
    client_addr: SocketAddr,
    request_time: i64,
    pong_time: i64,
) -> BytesMut {
    let mut buf = BytesMut::with_capacity(128);
    buf.put_u8(ID_CONNECTION_REQUEST_ACCEPTED);
    write_address(&mut buf, client_addr);
    buf.put_u16(0); // System index
    let dummy_addr: SocketAddr = "127.0.0.1:0".parse().unwrap();
    for _ in 0..10 {
        write_address(&mut buf, dummy_addr);
    }
    buf.put_i64(request_time);
    buf.put_i64(pong_time);
    buf
}

pub fn build_connected_pong(ping_time: i64, pong_time: i64) -> BytesMut {
    let mut buf = BytesMut::with_capacity(17);
    buf.put_u8(ID_CONNECTED_PONG);
    buf.put_i64(ping_time);
    buf.put_i64(pong_time);
    buf
}
