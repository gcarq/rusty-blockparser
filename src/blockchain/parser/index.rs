use bitcoin::hashes::{sha256d, Hash};
use std::collections::HashMap;
use std::convert::TryInto;
use std::fmt;
use std::io::Cursor;
use std::path::Path;

use byteorder::ReadBytesExt;
use rusty_leveldb::{DB, LdbIterator, Options};

use crate::ParserOptions;
use crate::common::Result;

const BLOCK_VALID_CHAIN: u64 = 4;
const BLOCK_HAVE_DATA: u64 = 8;

/// Holds the index of longest valid chain
pub struct ChainIndex {
    max_height: u64,
    block_index: HashMap<u64, BlockIndexRecord>,
    max_height_blk_index: HashMap<u64, u64>, // Maps blk_index to max_height found in the file
}

impl ChainIndex {
    pub fn new(options: &ParserOptions) -> Result<Self> {
        let path = options.blockchain_dir.join("index");
        let mut block_index = get_block_index(&path)?;
        let mut max_height_blk_index = HashMap::new();

        for (height, index_record) in &block_index {
            match max_height_blk_index.get(&index_record.blk_index) {
                Some(cur_height) if height > cur_height => {
                    max_height_blk_index.insert(index_record.blk_index, *height);
                }
                None => {
                    max_height_blk_index.insert(index_record.blk_index, *height);
                }
                _ => {}
            }
        }

        let min_height = options.range.start;
        let max_known_height = match block_index.keys().max() {
            Some(height) => *height,
            None => {
                return Err(format!("No block index record in {}", path.display()).into());
            }
        };
        let max_height = match options.range.end {
            Some(height) if height < max_known_height => height,
            Some(_) | None => max_known_height,
        };

        // Filter to only keep relevant block index
        if !options.range.is_default() {
            info!(target: "index", "Trimming block index from height {} to {} ...", min_height, max_height);
            block_index.retain(|height, _| {
                *height >= min_height.saturating_sub(1) && *height <= max_height
            });
        }

        Ok(Self {
            max_height,
            block_index,
            max_height_blk_index,
        })
    }

    /// Returns the `BlockIndexRecord` for the given height
    #[inline]
    pub fn get(&self, height: u64) -> Option<&BlockIndexRecord> {
        self.block_index.get(&height)
    }

    /// Returns the maximum height known
    #[inline]
    pub const fn max_height(&self) -> u64 {
        self.max_height
    }

    /// Returns the maximum height that can be found in the given blk_index
    #[inline]
    pub fn max_height_by_blk(&self, blk_index: u64) -> u64 {
        *self.max_height_blk_index.get(&blk_index).unwrap()
    }
}

/// Holds the metadata where the block data is stored,
/// See https://bitcoin.stackexchange.com/questions/28168/what-are-the-keys-used-in-the-blockchain-leveldb-ie-what-are-the-keyvalue-pair
pub struct BlockIndexRecord {
    pub block_hash: sha256d::Hash,
    pub blk_index: u64,
    pub data_offset: u64, // offset within the blk file
    version: u64,
    height: u64,
    status: u64,
    tx_count: u64,
}

impl BlockIndexRecord {
    fn from(key: &[u8], values: &[u8]) -> Result<Self> {
        let mut reader = Cursor::new(values);

        let block_hash: [u8; 32] = key
            .try_into()
            .map_err(|_| format!("leveldb: a block index key of {} bytes, not 32", key.len()))?;
        let version = read_varint(&mut reader)?;
        let height = read_varint(&mut reader)?;
        let status = read_varint(&mut reader)?;
        let tx_count = read_varint(&mut reader)?;
        let blk_index = read_varint(&mut reader)?;
        let data_offset = read_varint(&mut reader)?;

        Ok(BlockIndexRecord {
            block_hash: sha256d::Hash::from_byte_array(block_hash),
            version,
            height,
            status,
            tx_count,
            blk_index,
            data_offset,
        })
    }
}

impl fmt::Debug for BlockIndexRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BlockIndexRecord")
            .field("block_hash", &self.block_hash)
            .field("version", &self.version)
            .field("height", &self.height)
            .field("status", &self.status)
            .field("n_tx", &self.tx_count)
            .field("n_file", &self.blk_index)
            .field("n_data_pos", &self.data_offset)
            .finish()
    }
}

pub fn get_block_index(path: &Path) -> Result<HashMap<u64, BlockIndexRecord>> {
    info!(target: "index", "Reading index from {} ...", path.display());

    let mut block_index = HashMap::with_capacity(900000);
    let mut db_iter = DB::open(path, Options::default())?.new_iter()?;

    while db_iter.advance() {
        let Some((key, value)) = db_iter.current() else {
            continue;
        };
        if is_block_index_record(&key) {
            let record = BlockIndexRecord::from(&key[1..], &value)?;
            if record.status & (BLOCK_VALID_CHAIN | BLOCK_HAVE_DATA) > 0 {
                block_index.insert(record.height, record);
            }
        }
    }
    info!(target: "index", "Got longest chain with {} blocks ...", block_index.len());
    Ok(block_index)
}

#[inline]
fn is_block_index_record(data: &[u8]) -> bool {
    data.first() == Some(&b'b')
}

/// TODO: this is a wonky 1:1 translation from https://github.com/bitcoin/bitcoin
/// It is NOT the same as CompactSize.
fn read_varint(reader: &mut Cursor<&[u8]>) -> Result<u64> {
    let mut n = 0;
    loop {
        let ch_data = reader.read_u8()?;
        if n > u64::MAX >> 7 {
            return Err("leveldb: a varint too large for 64 bits".into());
        }
        n = (n << 7) | (ch_data & 0x7F) as u64;
        if ch_data & 0x80 > 0 {
            if n == u64::MAX {
                return Err("leveldb: a varint too large for 64 bits".into());
            }
            n += 1;
        } else {
            break;
        }
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blockchain::proto::block::Block;
    use crate::callbacks::Callback;
    use crate::{BlockHeightRange, ParserOptions};

    struct NoCallback;

    impl Callback for NoCallback {
        fn build_subcommand() -> clap::Command {
            unimplemented!("a callback of the tests only")
        }

        fn new(_matches: &clap::ArgMatches) -> Result<Self> {
            unimplemented!("a callback of the tests only")
        }

        fn on_start(&mut self, _block_height: u64) -> Result<()> {
            Ok(())
        }

        fn on_block(&mut self, _block: &Block, _block_height: u64) -> Result<()> {
            Ok(())
        }

        fn on_complete(&mut self, _block_height: u64) -> Result<()> {
            Ok(())
        }
    }

    fn options(dir: &Path) -> ParserOptions {
        ParserOptions {
            callback: Box::new(NoCallback),
            coin: crate::blockchain::parser::types::CoinType::from(
                crate::blockchain::parser::types::Bitcoin,
            ),
            verify: false,
            blockchain_dir: dir.to_path_buf(),
            log_level_filter: log::LevelFilter::Error,
            range: BlockHeightRange::new(0, None).unwrap(),
        }
    }

    #[test]
    fn a_block_index_key_that_is_not_32_bytes_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = DB::open(dir.path().join("index"), Options::default()).unwrap();
        db.put(b"b", &[0x01, 0x02]).unwrap();
        db.flush().unwrap();
        db.close().unwrap();
        assert!(get_block_index(&dir.path().join("index")).is_err(), "a 1-byte key was read as a block hash");
    }

    #[test]
    fn an_index_without_any_block_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = DB::open(dir.path().join("index"), Options::default()).unwrap();
        db.put(b"x", &[0x01]).unwrap();
        db.flush().unwrap();
        db.close().unwrap();
        assert!(ChainIndex::new(&options(dir.path())).is_err(), "an empty index was accepted");
    }

    #[test]
    fn a_varint_too_large_for_64_bits_is_an_error() {
        let raw = [0x80u8; 12];
        let mut reader = Cursor::new(&raw[..]);
        assert!(read_varint(&mut reader).is_err(), "a 12-byte varint was accepted");
    }
}
