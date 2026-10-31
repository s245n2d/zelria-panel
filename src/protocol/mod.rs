pub mod packets;
pub mod world;

use std::io::{Cursor, Read, Write};
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;

pub const BEDROCK_GAME_PACKET: u8 = 0xfe;

// --- Primitive Bedrock Writers / Readers ---

pub fn write_var_uint(buf: &mut Vec<u8>, mut val: u32) {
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

pub fn write_var_int(buf: &mut Vec<u8>, val: i32) {
    let zigzag = ((val << 1) ^ (val >> 31)) as u32;
    write_var_uint(buf, zigzag);
}

pub fn write_var_ulong(buf: &mut Vec<u8>, mut val: u64) {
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

pub fn write_var_long(buf: &mut Vec<u8>, val: i64) {
    let zigzag = ((val << 1) ^ (val >> 63)) as u64;
    write_var_ulong(buf, zigzag);
}

pub fn write_string(buf: &mut Vec<u8>, s: &str) {
    write_var_uint(buf, s.len() as u32);
    buf.extend_from_slice(s.as_bytes());
}

pub fn write_block_pos(buf: &mut Vec<u8>, x: i32, y: i32, z: i32) {
    write_var_int(buf, x);
    write_var_int(buf, y);
    write_var_int(buf, z);
}

pub fn write_vec3(buf: &mut Vec<u8>, x: f32, y: f32, z: f32) {
    buf.extend_from_slice(&x.to_le_bytes());
    buf.extend_from_slice(&y.to_le_bytes());
    buf.extend_from_slice(&z.to_le_bytes());
}

pub fn read_var_uint(cursor: &mut Cursor<&[u8]>) -> Option<u32> {
    let mut val = 0u32;
    for i in 0..5 {
        let mut b = [0u8; 1];
        if cursor.read_exact(&mut b).is_err() {
            return None;
        }
        let byte = b[0];
        val |= u32::from(byte & 0x7f) << (i * 7);
        if byte & 0x80 == 0 {
            return Some(val);
        }
    }
    None
}

pub fn read_var_int(cursor: &mut Cursor<&[u8]>) -> Option<i32> {
    let u = read_var_uint(cursor)?;
    Some(((u >> 1) as i32) ^ -((u & 1) as i32))
}

pub fn read_f32(cursor: &mut Cursor<&[u8]>) -> Option<f32> {
    let mut b = [0u8; 4];
    cursor.read_exact(&mut b).ok()?;
    Some(f32::from_le_bytes(b))
}

pub fn read_u8(cursor: &mut Cursor<&[u8]>) -> Option<u8> {
    let mut b = [0u8; 1];
    cursor.read_exact(&mut b).ok()?;
    Some(b[0])
}

pub fn read_i16(cursor: &mut Cursor<&[u8]>) -> Option<i16> {
    let mut b = [0u8; 2];
    cursor.read_exact(&mut b).ok()?;
    Some(i16::from_le_bytes(b))
}

pub fn read_u16(cursor: &mut Cursor<&[u8]>) -> Option<u16> {
    let mut b = [0u8; 2];
    cursor.read_exact(&mut b).ok()?;
    Some(u16::from_le_bytes(b))
}

pub fn read_block_pos(cursor: &mut Cursor<&[u8]>) -> Option<(i32, i32, i32)> {
    let x = read_var_int(cursor)?;
    let y = read_var_int(cursor)?;
    let z = read_var_int(cursor)?;
    Some((x, y, z))
}

pub fn read_var_ulong(cursor: &mut Cursor<&[u8]>) -> Option<u64> {
    let mut val = 0u64;
    for i in 0..10 {
        let mut b = [0u8; 1];
        if cursor.read_exact(&mut b).is_err() {
            return None;
        }
        let byte = b[0];
        val |= u64::from(byte & 0x7f) << (i * 7);
        if byte & 0x80 == 0 {
            return Some(val);
        }
    }
    None
}

pub fn read_string(cursor: &mut Cursor<&[u8]>) -> Option<String> {
    let len = read_var_uint(cursor)? as usize;
    if len > 65536 {
        return None;
    }
    let mut bytes = vec![0u8; len];
    cursor.read_exact(&mut bytes).ok()?;
    String::from_utf8(bytes).ok()
}

// --- Batch Framing (Encoder / Decoder) ---

#[derive(Debug)]
pub struct DecodedGamePacket {
    pub id: u16,
    pub payload: Vec<u8>,
}

/// Decodes a raw NetherNet or RakNet batch buffer (without 0xfe prefix) into individual Bedrock game packets.
pub fn decode_batch(raw_batch: &[u8], compressed: bool) -> Result<Vec<DecodedGamePacket>, String> {
    if raw_batch.is_empty() {
        return Err("Empty batch".into());
    }

    let decompressed = if !compressed {
        raw_batch.to_vec()
    } else {
        let method = raw_batch[0];
        let payload = &raw_batch[1..];
        match method {
            0x00 => {
                // Zlib raw deflate
                let mut decoder = DeflateDecoder::new(payload);
                let mut out = Vec::new();
                decoder
                    .read_to_end(&mut out)
                    .map_err(|e| format!("Deflate decompression failed: {e}"))?;
                out
            }
            0xff => payload.to_vec(),
            other => return Err(format!("Unsupported compression method: 0x{other:02x}")),
        }
    };

    let mut packets = Vec::new();
    let mut cursor = Cursor::new(decompressed.as_slice());
    let total_len = decompressed.len() as u64;

    while cursor.position() < total_len {
        let pkt_len = read_var_uint(&mut cursor).ok_or("Failed to read packet length")? as usize;
        let start_pos = cursor.position() as usize;
        let header = read_var_uint(&mut cursor).ok_or("Failed to read packet header")?;
        let after_header_pos = cursor.position() as usize;
        let header_size = after_header_pos - start_pos;
        if pkt_len < header_size {
            return Err("Packet length smaller than header".into());
        }
        let payload_len = pkt_len - header_size;
        let remaining = (total_len as usize).saturating_sub(after_header_pos);
        if payload_len > remaining {
            return Err("Packet payload exceeds batch buffer".into());
        }
        let mut payload = vec![0u8; payload_len];
        cursor
            .read_exact(&mut payload)
            .map_err(|e| e.to_string())?;
        let packet_id = (header & 0x3ff) as u16;
        packets.push(DecodedGamePacket {
            id: packet_id,
            payload,
        });
    }

    Ok(packets)
}

/// Encodes one or more `(packet_id, payload)` pairs into a NetherNet batch (without 0xfe prefix).
pub fn encode_batch(packets: &[(u16, Vec<u8>)], compressed: bool) -> Vec<u8> {
    let mut inner = Vec::new();
    for (packet_id, payload) in packets {
        let mut header_buf = Vec::with_capacity(4);
        let header_val = u32::from(*packet_id) & 0x3fff;
        write_var_uint(&mut header_buf, header_val);

        let total_len = (header_buf.len() + payload.len()) as u32;
        write_var_uint(&mut inner, total_len);
        inner.extend_from_slice(&header_buf);
        inner.extend_from_slice(payload);
    }

    if !compressed {
        inner
    } else {
        let mut out = Vec::with_capacity(1 + inner.len());
        out.push(0x00); // Zlib deflate
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::new(6));
        let _ = encoder.write_all(&inner);
        if let Ok(compressed_bytes) = encoder.finish() {
            out.extend_from_slice(&compressed_bytes);
        }
        out
    }
}
