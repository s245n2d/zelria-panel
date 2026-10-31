use bytes::{Buf, BufMut, BytesMut};
use std::net::SocketAddr;
use std::time::Instant;
use crate::raknet::packet::write_u24_le;

#[derive(Debug)]
pub struct RakNetSession {
    pub addr: SocketAddr,
    pub client_guid: u64,
    pub mtu_size: u16,
    pub send_seq_num: u32,
    pub reliable_frame_index: u32,
    pub order_frame_index: u32,
    pub last_seen: Instant,
    pub connected: bool,
}

impl RakNetSession {
    pub fn new(addr: SocketAddr, client_guid: u64, mtu_size: u16) -> Self {
        Self {
            addr,
            client_guid,
            mtu_size,
            send_seq_num: 0,
            reliable_frame_index: 0,
            order_frame_index: 0,
            last_seen: Instant::now(),
            connected: false,
        }
    }

    /// Encapsulates a payload in a Reliable Ordered RakNet FrameSet packet (0x84)
    pub fn build_reliable_ordered_frameset(&mut self, payload: &[u8]) -> BytesMut {
        let mut buf = BytesMut::with_capacity(16 + payload.len());
        buf.put_u8(0x84); // FrameSet packet header
        write_u24_le(&mut buf, self.send_seq_num);
        self.send_seq_num = self.send_seq_num.wrapping_add(1);

        // Reliability = 3 (ReliableOrdered) => (3 << 5) = 0x60
        buf.put_u8(3 << 5);
        // Length in bits
        buf.put_u16((payload.len() * 8) as u16);
        // Reliable frame index
        write_u24_le(&mut buf, self.reliable_frame_index);
        self.reliable_frame_index = self.reliable_frame_index.wrapping_add(1);
        // Ordered frame index
        write_u24_le(&mut buf, self.order_frame_index);
        self.order_frame_index = self.order_frame_index.wrapping_add(1);
        // Order channel = 0
        buf.put_u8(0);
        // Payload
        buf.put_slice(payload);
        buf
    }
}

pub struct DecodedFrame {
    pub payload: Vec<u8>,
}

/// Parses a RakNet FrameSet packet (0x80..=0x8d) into sequence number and inner frames
pub fn decode_frameset(mut data: &[u8]) -> Option<(u32, Vec<DecodedFrame>)> {
    if data.len() < 4 {
        return None;
    }
    let _header = data.get_u8();
    let seq_num = crate::raknet::packet::read_u24_le(&mut data)?;
    let mut frames = Vec::new();

    while data.len() >= 3 {
        let flags = data.get_u8();
        let reliability = (flags & 0xe0) >> 5;
        let is_split = (flags & 0x10) != 0;

        let bit_length = data.get_u16();
        let byte_length = ((bit_length + 7) / 8) as usize;

        // Reliable (2, 3, 4, 6, 7)
        if matches!(reliability, 2 | 3 | 4 | 6 | 7) {
            let _reliable_index = crate::raknet::packet::read_u24_le(&mut data)?;
        }
        // Sequenced (1, 4)
        if matches!(reliability, 1 | 4) {
            let _seq_index = crate::raknet::packet::read_u24_le(&mut data)?;
        }
        // Ordered (1, 3, 4, 7)
        if matches!(reliability, 1 | 3 | 4 | 7) {
            let _order_index = crate::raknet::packet::read_u24_le(&mut data)?;
            if data.is_empty() {
                break;
            }
            let _order_channel = data.get_u8();
        }

        if is_split {
            if data.len() < 10 {
                break;
            }
            let _compound_size = data.get_u32();
            let _compound_id = data.get_u16();
            let _index = data.get_u32();
        }

        if data.len() < byte_length {
            break;
        }
        let payload = data[..byte_length].to_vec();
        data.advance(byte_length);
        frames.push(DecodedFrame { payload });
    }

    Some((seq_num, frames))
}
