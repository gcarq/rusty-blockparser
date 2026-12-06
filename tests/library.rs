//! The library, used the way #114 asks for it: from outside the crate, with a callback of one's own.

use std::io::Cursor;

use rusty_blockparser::blockchain::parser::reader::BlockchainRead;
use rusty_blockparser::blockchain::parser::types::{Bitcoin, CoinType};
use rusty_blockparser::blockchain::proto::block::Block;
use rusty_blockparser::callbacks::Callback;
use rusty_blockparser::common::Result;
use rusty_blockparser::{BlockHeightRange, ParserOptions};

/// A callback that only counts: it never has to build a command line.
#[derive(Default)]
struct Counter(usize);

impl Callback for Counter {
    fn build_subcommand() -> clap::Command {
        unimplemented!("this callback is never built from a command line")
    }

    fn new(_matches: &clap::ArgMatches) -> Result<Self> {
        unimplemented!("this callback is never built from a command line")
    }

    fn on_start(&mut self, _block_height: u64) -> Result<()> {
        Ok(())
    }

    fn on_block(&mut self, _block: &Block, _block_height: u64) -> Result<()> {
        self.0 += 1;
        Ok(())
    }

    fn on_complete(&mut self, _block_height: u64) -> Result<()> {
        Ok(())
    }

    fn show_progress(&self) -> bool {
        false
    }
}

/// One block: an all-zero header, and one transaction of one input and one output.
fn block() -> Vec<u8> {
    let mut bytes = vec![0u8; 80];
    bytes.push(1); // one transaction
    bytes.extend(2u32.to_le_bytes());
    bytes.push(1);
    bytes.extend([0u8; 32]);
    bytes.extend([0xff; 4]);
    bytes.push(0);
    bytes.extend([0xff; 4]);
    bytes.push(1);
    bytes.extend(50_0000_0000u64.to_le_bytes());
    bytes.push(0);
    bytes.extend([0u8; 4]);
    bytes
}

#[test]
fn a_block_is_read_from_bytes() {
    let raw = block();
    let size = raw.len() as u32;
    let mut reader = Cursor::new(raw);
    let block = reader.read_block(size, &CoinType::from(Bitcoin)).unwrap();
    assert_eq!(block.txs.len(), 1);
    assert_eq!(block.header.value.version, 0);
}

#[test]
fn a_callback_and_a_range_are_built_from_outside() {
    let raw = block();
    let mut reader = Cursor::new(raw.clone());
    let block = reader.read_block(raw.len() as u32, &CoinType::from(Bitcoin)).unwrap();
    let mut callback = Counter::default();
    callback.on_block(&block, 0).unwrap();
    assert_eq!(callback.0, 1);

    let options = ParserOptions {
        callback: Box::new(Counter::default()),
        coin: CoinType::from(Bitcoin),
        verify: false,
        blockchain_dir: std::path::PathBuf::from("/nonexistent"),
        log_level_filter: log::LevelFilter::Error,
        range: BlockHeightRange::new(0, None).unwrap(),
    };
    assert_eq!(options.range.to_string(), "0..HEAD");
    assert_eq!(options.coin.name, "Bitcoin");
}
