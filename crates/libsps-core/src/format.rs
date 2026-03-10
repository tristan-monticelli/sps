use std::io::{self, Read, Write};

/// Magic bytes: "SPS\0"
pub const MAGIC: [u8; 4] = [0x53, 0x50, 0x53, 0x00];

/// Format version
pub const VERSION: (u8, u8, u8) = (1, 0, 0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ColorMode {
    /// YCbCr 4:2:0 — photos, chroma subsampled before DWT
    YCbCr420 = 0,
    /// RGB direct — graphics, icons, alpha-heavy images
    Rgb = 1,
}

impl ColorMode {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::YCbCr420),
            1 => Some(Self::Rgb),
            _ => None,
        }
    }
}

bitflags::bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Flags: u8 {
        const QUAD_TREE = 0b0000_0001;
        const ALPHA     = 0b0000_0010;
    }
}

/// File header — fixed size, immediately after MAGIC.
///
/// Binary layout (22 bytes total):
/// ```text
/// [0..3]   magic (validated separately)
/// [4]      version_major
/// [5]      version_minor
/// [6]      version_patch
/// [7..10]  width (u32 LE)
/// [11..14] height (u32 LE)
/// [15]     bit_depth (8 or 10)
/// [16]     color_mode
/// [17]     flags
/// [18]     num_levels (DWT decomposition levels)
/// [19]     quality (1-100, for dequantization)
/// [20..21] num_layers (u16 LE, entries in index table)
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    pub version: (u8, u8, u8),
    pub width: u32,
    pub height: u32,
    pub bit_depth: u8,
    pub color_mode: ColorMode,
    pub flags: Flags,
    pub num_levels: u8,
    pub quality: u8,
    pub num_layers: u16,
}

/// Size of the header in bytes (excluding magic).
pub const HEADER_SIZE: usize = 18;

/// Size of magic + header.
pub const MAGIC_HEADER_SIZE: usize = 4 + HEADER_SIZE;

impl Header {
    pub fn has_alpha(&self) -> bool {
        self.flags.contains(Flags::ALPHA)
    }

    pub fn has_quad_tree(&self) -> bool {
        self.flags.contains(Flags::QUAD_TREE)
    }

    pub fn write_to<W: Write>(&self, w: &mut W) -> io::Result<()> {
        w.write_all(&MAGIC)?;
        w.write_all(&[self.version.0, self.version.1, self.version.2])?;
        w.write_all(&self.width.to_le_bytes())?;
        w.write_all(&self.height.to_le_bytes())?;
        w.write_all(&[self.bit_depth, self.color_mode as u8, self.flags.bits()])?;
        w.write_all(&[self.num_levels, self.quality])?;
        w.write_all(&self.num_layers.to_le_bytes())?;
        Ok(())
    }

    pub fn read_from<R: Read>(r: &mut R) -> io::Result<Self> {
        let mut magic = [0u8; 4];
        r.read_exact(&mut magic)?;
        if magic != MAGIC {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid SPS magic bytes",
            ));
        }

        let mut ver = [0u8; 3];
        r.read_exact(&mut ver)?;

        let mut dim = [0u8; 4];
        r.read_exact(&mut dim)?;
        let width = u32::from_le_bytes(dim);
        r.read_exact(&mut dim)?;
        let height = u32::from_le_bytes(dim);

        let mut meta = [0u8; 5];
        r.read_exact(&mut meta)?;
        let bit_depth = meta[0];
        let color_mode = ColorMode::from_u8(meta[1]).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "unknown color mode")
        })?;
        let flags = Flags::from_bits(meta[2]).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "unknown flags")
        })?;
        let num_levels = meta[3];
        let quality = meta[4];

        let mut nl = [0u8; 2];
        r.read_exact(&mut nl)?;
        let num_layers = u16::from_le_bytes(nl);

        Ok(Header {
            version: (ver[0], ver[1], ver[2]),
            width,
            height,
            bit_depth,
            color_mode,
            flags,
            num_levels,
            quality,
            num_layers,
        })
    }
}

/// One entry in the resolution index table.
///
/// Binary layout (14 bytes):
/// ```text
/// [0..1]  target_width (u16 LE) — resolution breakpoint (375, 768, 1200, 1920, 3840...)
/// [2..9]  offset (u64 LE) — byte offset from file start
/// [10..13] length (u32 LE) — layer byte size
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndexEntry {
    pub target_width: u16,
    pub offset: u64,
    pub length: u32,
}

pub const INDEX_ENTRY_SIZE: usize = 14;

impl IndexEntry {
    pub fn write_to<W: Write>(&self, w: &mut W) -> io::Result<()> {
        w.write_all(&self.target_width.to_le_bytes())?;
        w.write_all(&self.offset.to_le_bytes())?;
        w.write_all(&self.length.to_le_bytes())?;
        Ok(())
    }

    pub fn read_from<R: Read>(r: &mut R) -> io::Result<Self> {
        let mut buf2 = [0u8; 2];
        let mut buf8 = [0u8; 8];
        let mut buf4 = [0u8; 4];

        r.read_exact(&mut buf2)?;
        let target_width = u16::from_le_bytes(buf2);

        r.read_exact(&mut buf8)?;
        let offset = u64::from_le_bytes(buf8);

        r.read_exact(&mut buf4)?;
        let length = u32::from_le_bytes(buf4);

        Ok(IndexEntry {
            target_width,
            offset,
            length,
        })
    }
}

/// Read the full index table from a reader positioned right after the header.
pub fn read_index_table<R: Read>(r: &mut R, count: u16) -> io::Result<Vec<IndexEntry>> {
    (0..count).map(|_| IndexEntry::read_from(r)).collect()
}

/// Write the full index table.
pub fn write_index_table<W: Write>(w: &mut W, entries: &[IndexEntry]) -> io::Result<()> {
    for e in entries {
        e.write_to(w)?;
    }
    Ok(())
}

/// A layer chunk: compressed data + XXH3 integrity hash.
///
/// Binary layout:
/// ```text
/// [0..N-8]  data (rANS compressed coefficients)
/// [N-8..N]  xxh3_hash (u64 LE)
/// ```
#[derive(Debug, Clone)]
pub struct LayerChunk {
    pub data: Vec<u8>,
    pub xxh3_hash: u64,
}

impl LayerChunk {
    pub fn new(data: Vec<u8>) -> Self {
        let hash = xxhash_rust::xxh3::xxh3_64(&data);
        Self {
            data,
            xxh3_hash: hash,
        }
    }

    pub fn verify(&self) -> bool {
        xxhash_rust::xxh3::xxh3_64(&self.data) == self.xxh3_hash
    }

    pub fn write_to<W: Write>(&self, w: &mut W) -> io::Result<()> {
        w.write_all(&self.data)?;
        w.write_all(&self.xxh3_hash.to_le_bytes())?;
        Ok(())
    }

    /// Read a layer chunk given the total size (data + 8 bytes hash).
    pub fn read_from<R: Read>(r: &mut R, total_size: usize) -> io::Result<Self> {
        if total_size < 8 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "layer chunk too small",
            ));
        }
        let data_size = total_size - 8;
        let mut data = vec![0u8; data_size];
        r.read_exact(&mut data)?;

        let mut hash_buf = [0u8; 8];
        r.read_exact(&mut hash_buf)?;
        let xxh3_hash = u64::from_le_bytes(hash_buf);

        Ok(Self { data, xxh3_hash })
    }
}

/// Complete SPS file structure (in-memory representation).
#[derive(Debug, Clone)]
pub struct SpsFile {
    pub header: Header,
    pub index: Vec<IndexEntry>,
    pub layers: Vec<LayerChunk>,
}

impl SpsFile {
    /// Serialize the full file to a writer.
    pub fn write_to<W: Write>(&self, w: &mut W) -> io::Result<()> {
        self.header.write_to(w)?;
        write_index_table(w, &self.index)?;
        for layer in &self.layers {
            layer.write_to(w)?;
        }
        Ok(())
    }

    /// Deserialize a full file from a reader.
    pub fn read_from<R: Read>(r: &mut R) -> io::Result<Self> {
        let header = Header::read_from(r)?;
        let index = read_index_table(r, header.num_layers)?;
        let mut layers = Vec::with_capacity(index.len());
        for entry in &index {
            let chunk = LayerChunk::read_from(r, entry.length as usize)?;
            layers.push(chunk);
        }
        Ok(Self {
            header,
            index,
            layers,
        })
    }

    /// Verify integrity of all layers. Returns index of first corrupt layer, or None if all OK.
    pub fn verify_all(&self) -> Option<usize> {
        self.layers.iter().position(|l| !l.verify())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_header() -> Header {
        Header {
            version: VERSION,
            width: 1920,
            height: 1080,
            bit_depth: 8,
            color_mode: ColorMode::YCbCr420,
            flags: Flags::ALPHA,
            num_levels: 5,
            quality: 85,
            num_layers: 3,
        }
    }

    #[test]
    fn header_roundtrip() {
        let h = sample_header();
        let mut buf = Vec::new();
        h.write_to(&mut buf).unwrap();
        assert_eq!(buf.len(), MAGIC_HEADER_SIZE);

        let h2 = Header::read_from(&mut &buf[..]).unwrap();
        assert_eq!(h, h2);
    }

    #[test]
    fn invalid_magic_rejected() {
        let buf = [0x00, 0x00, 0x00, 0x00];
        let result = Header::read_from(&mut &buf[..]);
        assert!(result.is_err());
    }

    #[test]
    fn index_entry_roundtrip() {
        let entry = IndexEntry {
            target_width: 1920,
            offset: 12345,
            length: 6789,
        };
        let mut buf = Vec::new();
        entry.write_to(&mut buf).unwrap();
        assert_eq!(buf.len(), INDEX_ENTRY_SIZE);

        let entry2 = IndexEntry::read_from(&mut &buf[..]).unwrap();
        assert_eq!(entry, entry2);
    }

    #[test]
    fn layer_chunk_integrity() {
        let data = vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10];
        let chunk = LayerChunk::new(data.clone());
        assert!(chunk.verify());

        let mut corrupt = chunk.clone();
        corrupt.data[0] = 255;
        assert!(!corrupt.verify());
    }

    #[test]
    fn layer_chunk_roundtrip() {
        let data = vec![42u8; 100];
        let chunk = LayerChunk::new(data);
        let total_size = chunk.data.len() + 8;

        let mut buf = Vec::new();
        chunk.write_to(&mut buf).unwrap();
        assert_eq!(buf.len(), total_size);

        let chunk2 = LayerChunk::read_from(&mut &buf[..], total_size).unwrap();
        assert_eq!(chunk.data, chunk2.data);
        assert_eq!(chunk.xxh3_hash, chunk2.xxh3_hash);
        assert!(chunk2.verify());
    }

    #[test]
    fn full_file_roundtrip() {
        let layers: Vec<LayerChunk> = (0..3)
            .map(|i| LayerChunk::new(vec![i as u8; 50 + i * 30]))
            .collect();

        // Compute index entries with real offsets
        let index_start = MAGIC_HEADER_SIZE as u64 + (3 * INDEX_ENTRY_SIZE) as u64;
        let mut offset = index_start;
        let index: Vec<IndexEntry> = layers
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let len = (l.data.len() + 8) as u32;
                let entry = IndexEntry {
                    target_width: [375, 768, 1920][i],
                    offset,
                    length: len,
                };
                offset += len as u64;
                entry
            })
            .collect();

        let file = SpsFile {
            header: Header {
                version: VERSION,
                width: 3840,
                height: 2160,
                bit_depth: 8,
                color_mode: ColorMode::YCbCr420,
                flags: Flags::empty(),
                num_levels: 6,
                quality: 85,
                num_layers: 3,
            },
            index,
            layers,
        };

        let mut buf = Vec::new();
        file.write_to(&mut buf).unwrap();

        let file2 = SpsFile::read_from(&mut &buf[..]).unwrap();
        assert_eq!(file.header, file2.header);
        assert_eq!(file.index, file2.index);
        assert_eq!(file.layers.len(), file2.layers.len());
        assert!(file2.verify_all().is_none());
    }
}
