// ---------------------------------------------------------------------------
// UDPRDMA (Reliable RDMA over UDP for PS2 IOP) wire constants & framing.
// Verified against rickgaiser/neutrino iop/udpfs/src/udprdma_packet.h and
// pc/udpfs_server.py.
// ---------------------------------------------------------------------------

pub const UDPFS_PORT: u16 = 0xF5F6; // 62966
pub const UDPRDMA_SVC_UDPFS: u16 = 0xF5F5;

pub const PT_DISCOVERY: u8 = 0;
pub const PT_INFORM: u8 = 1;
pub const PT_DATA: u8 = 2;

pub const DF_ACK: u8 = 1 << 0;
pub const DF_FIN: u8 = 1 << 1;

pub const MAX_DATA_PAYLOAD: usize = 1408; // 11 * 128B (DMA-optimal within 1500 MTU)
pub const SEND_WINDOW: usize = 8;
pub const WINDOW_ACK_TIMEOUT_MS: u64 = 100;
pub const MAX_WINDOW_RETRIES: usize = 4;

/// 2-byte UDPRDMA base header: packet_type (4 bits) | seq_nr (12 bits).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BaseHeader {
    pub packet_type: u8,
    pub seq_nr: u16,
}

impl BaseHeader {
    pub fn pack(self) -> [u8; 2] {
        let v: u16 = ((self.packet_type as u16) & 0x0F) | ((self.seq_nr & 0x0FFF) << 4);
        v.to_le_bytes()
    }

    pub fn unpack(buf: &[u8]) -> Option<Self> {
        if buf.len() < 2 {
            return None;
        }
        let v = u16::from_le_bytes([buf[0], buf[1]]);
        Some(Self {
            packet_type: (v & 0x0F) as u8,
            seq_nr: (v >> 4) & 0x0FFF,
        })
    }
}

/// 4-byte Discovery / Inform header: service_id (u16 LE) | port (u16 LE).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiscHeader {
    pub service_id: u16,
    pub port: u16,
}

impl DiscHeader {
    pub fn pack(self) -> [u8; 4] {
        let mut out = [0u8; 4];
        out[0..2].copy_from_slice(&self.service_id.to_le_bytes());
        out[2..4].copy_from_slice(&self.port.to_le_bytes());
        out
    }

    pub fn unpack(buf: &[u8]) -> Option<Self> {
        if buf.len() < 4 {
            return None;
        }
        Some(Self {
            service_id: u16::from_le_bytes([buf[0], buf[1]]),
            port: u16::from_le_bytes([buf[2], buf[3]]),
        })
    }
}

/// 4-byte Data header:
/// seq_nr_ack (12) | flags (2) | hdr_word_count (4) | data_byte_count (14).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DataHeader {
    pub seq_nr_ack: u16,
    pub flags: u8,
    pub hdr_word_count: u8,
    pub data_byte_count: u16,
}

impl DataHeader {
    pub fn pack(self) -> [u8; 4] {
        let v: u32 = ((self.seq_nr_ack as u32) & 0x0FFF)
            | (((self.flags as u32) & 0x03) << 12)
            | (((self.hdr_word_count as u32) & 0x0F) << 14)
            | (((self.data_byte_count as u32) & 0x3FFF) << 18);
        v.to_le_bytes()
    }

    pub fn unpack(buf: &[u8]) -> Option<Self> {
        if buf.len() < 4 {
            return None;
        }
        let v = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
        Some(Self {
            seq_nr_ack: (v & 0x0FFF) as u16,
            flags: ((v >> 12) & 0x03) as u8,
            hdr_word_count: ((v >> 14) & 0x0F) as u8,
            data_byte_count: ((v >> 18) & 0x3FFF) as u16,
        })
    }

    #[inline]
    pub fn hdr_bytes(self) -> usize {
        (self.hdr_word_count as usize) * 4
    }

    #[inline]
    pub fn payload_bytes(self) -> usize {
        self.hdr_bytes() + (self.data_byte_count as usize)
    }
}

/// Pick the optimal DMA-aligned chunk size that minimizes packet count while
/// maximizing DMA block alignment (512B > 256B > 128B), matching neutrino's table.
pub fn optimal_chunk_size(total_bytes: usize) -> usize {
    if total_bytes == 0 {
        return MAX_DATA_PAYLOAD;
    }
    let candidates: [(usize, usize); 3] = [(1024, 512), (1280, 256), (1408, 128)];
    let mut best_chunk = 1408usize;
    let mut best_packets = total_bytes.div_ceil(1408);
    let mut best_align = 128usize;

    for (max_chunk, align) in candidates {
        let pkts = total_bytes.div_ceil(max_chunk);
        if pkts < best_packets || (pkts == best_packets && align > best_align) {
            best_packets = pkts;
            best_chunk = max_chunk;
            best_align = align;
        }
    }
    best_chunk
}

#[inline]
pub fn seq_next(seq: u16) -> u16 {
    seq.wrapping_add(1) & 0x0FFF
}

#[inline]
pub fn seq_prev(seq: u16) -> u16 {
    seq.wrapping_sub(1) & 0x0FFF
}

/// True if `seq` is strictly ahead of `acked` in 12-bit modular arithmetic.
#[inline]
pub fn seq_is_unacked(seq: u16, acked: u16) -> bool {
    let diff = seq.wrapping_sub(acked).wrapping_sub(1) & 0x0FFF;
    diff < 2048
}

#[inline]
pub fn seq_in_flight(tx_seq_nr: u16, tx_seq_nr_acked: u16) -> usize {
    (tx_seq_nr.wrapping_sub(tx_seq_nr_acked).wrapping_sub(1) & 0x0FFF) as usize
}
