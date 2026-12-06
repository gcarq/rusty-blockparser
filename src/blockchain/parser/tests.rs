//! End-to-end tests of the parser: a temporary directory holding a `blk` file and a leveldb index, laid out the way
//! Bitcoin Core lays them out, read back through `ChainStorage` and `BlockchainParser`. No node and no network.

use std::fs::File;
use std::io::{Seek, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

use rusty_leveldb::{DB, Options};

use super::BlockchainParser;
use super::chain::ChainStorage;
use super::types::{Bitcoin, CoinType};
use crate::blockchain::proto::block::Block;
use crate::callbacks::Callback;
use crate::common::Result;
use crate::{BlockHeightRange, ParserOptions};

/// The heights the parser hands to the callback, in the order it hands them over.
#[derive(Clone, Default)]
struct Heights(Arc<Mutex<Vec<u64>>>);

impl Heights {
    fn take(&self) -> Vec<u64> {
        self.0.lock().unwrap().clone()
    }
}

impl Callback for Heights {
    fn build_subcommand() -> clap::Command {
        unimplemented!("a callback of the tests only")
    }

    fn new(_matches: &clap::ArgMatches) -> Result<Self> {
        unimplemented!("a callback of the tests only")
    }

    fn on_start(&mut self, _block_height: u64) -> Result<()> {
        Ok(())
    }

    fn on_block(&mut self, _block: &Block, block_height: u64) -> Result<()> {
        self.0.lock().unwrap().push(block_height);
        Ok(())
    }

    fn on_complete(&mut self, _block_height: u64) -> Result<()> {
        Ok(())
    }

    fn show_progress(&self) -> bool {
        false
    }
}

/// Bitcoin Core's VARINT, as the block index stores it: seven bits a byte, and every continuation byte subtracts
/// one from what is left to write.
fn write_varint(n: u64, out: &mut Vec<u8>) {
    let mut bytes = vec![(n & 0x7f) as u8];
    let mut rest = n;
    while rest > 0x7f {
        rest = (rest >> 7) - 1;
        bytes.push((rest & 0x7f) as u8);
    }
    bytes.reverse();
    let last = bytes.len() - 1;
    for byte in &mut bytes[..last] {
        *byte |= 0x80;
    }
    out.extend(bytes);
}

/// One transaction: version 2, one input, one output, both scripts empty.
fn tx() -> Vec<u8> {
    let mut bytes = 2u32.to_le_bytes().to_vec();
    bytes.push(1); // one input
    bytes.extend([0u8; 32]);
    bytes.extend([0xff; 4]); // outpoint: the null one
    bytes.push(0); // script_sig, empty
    bytes.extend([0xff; 4]); // sequence
    bytes.push(1); // one output
    bytes.extend(50_0000_0000u64.to_le_bytes());
    bytes.push(0); // script_pubkey, empty
    bytes.extend([0u8; 4]); // locktime
    bytes
}

/// One block: an all-zero header, then `txs` copies of `tx()`. The header fields are not checked, the tests do not
/// ask for `--verify`.
fn block(txs: u64) -> Vec<u8> {
    let mut bytes = vec![0u8; 80];
    write_varint(txs, &mut bytes);
    for _ in 0..txs {
        bytes.extend(tx());
    }
    bytes
}

/// Writes `blocks` blocks to `blk00000.dat` in `dir`, and one index record for each, at heights 0 to blocks - 1.
fn chain(dir: &Path, blocks: u64) {
    let body = block(1);
    let mut offsets = Vec::new();
    {
        let mut file = File::create(dir.join("blk00000.dat")).unwrap();
        for _ in 0..blocks {
            file.write_all(&[0xf9, 0xbe, 0xb4, 0xd9]).unwrap(); // the mainnet magic
            file.write_all(&(body.len() as u32).to_le_bytes()).unwrap();
            offsets.push(file.stream_position().unwrap());
            file.write_all(&body).unwrap();
        }
    }

    let mut db = DB::open(dir.join("index"), Options::default()).unwrap();
    for (height, offset) in offsets.iter().enumerate() {
        let mut value = Vec::new();
        write_varint(1, &mut value); // version
        write_varint(height as u64, &mut value); // height
        write_varint(12, &mut value); // status: BLOCK_HAVE_DATA | BLOCK_VALID_CHAIN
        write_varint(1, &mut value); // transaction count
        write_varint(0, &mut value); // the blk file, blk00000.dat
        write_varint(*offset, &mut value); // where the block starts in it
        let mut key = vec![b'b'];
        key.extend((height as u64).to_le_bytes());
        key.resize(33, 0);
        db.put(&key, &value).unwrap();
    }
    db.flush().unwrap();
    db.close().unwrap();
}

/// A parser over the chain in `dir`, with nothing verified, and the heights it hands to its callback.
fn parser(dir: &Path, start: u64, end: Option<u64>) -> (BlockchainParser, Heights) {
    let heights = Heights::default();
    let options = ParserOptions {
        callback: Box::new(heights.clone()),
        coin: CoinType::from(Bitcoin),
        verify: false,
        blockchain_dir: dir.to_path_buf(),
        log_level_filter: log::LevelFilter::Error,
        range: BlockHeightRange::new(start, end).unwrap(),
    };
    let storage = ChainStorage::new(&options).unwrap();
    (BlockchainParser::new(options, storage), heights)
}

/// The heights a whole run parses, in order.
fn parse(dir: &Path, start: u64, end: Option<u64>) -> Vec<u64> {
    let (mut parser, heights) = parser(dir, start, end);
    parser.start().unwrap();
    heights.take()
}

#[test]
fn every_block_of_the_chain_is_parsed() {
    let dir = tempfile::tempdir().unwrap();
    chain(dir.path(), 4);
    assert_eq!(parse(dir.path(), 0, None), vec![0, 1, 2, 3]);
}

#[test]
fn a_chain_of_one_block_reads_that_block() {
    let dir = tempfile::tempdir().unwrap();
    chain(dir.path(), 1);
    assert_eq!(parse(dir.path(), 0, None), vec![0]);
}

#[test]
fn the_last_block_of_the_range_is_parsed() {
    // README: "-e, --end <HEIGHT>  Specify last block for parsing (inclusive)"
    let dir = tempfile::tempdir().unwrap();
    chain(dir.path(), 4);
    assert_eq!(parse(dir.path(), 0, Some(2)), vec![0, 1, 2]);
}

#[test]
fn the_range_starts_where_it_says() {
    let dir = tempfile::tempdir().unwrap();
    chain(dir.path(), 4);
    assert_eq!(parse(dir.path(), 2, None), vec![2, 3]);
}

#[test]
fn remaining_counts_the_last_block() {
    let dir = tempfile::tempdir().unwrap();
    chain(dir.path(), 4);
    let (mut parser, _heights) = parser(dir.path(), 0, None);
    assert_eq!(parser.remaining(), 4);
    parser.start().unwrap();
    assert_eq!(parser.remaining(), 0);
}
