//! Rusty Blockparser as a library: the blockchain parser, its callbacks, and the options a run takes.
//!
//! The binary, `src/main.rs`, is a command line on top of it. A caller of its own reads the blocks of a `blk` file
//! directory with [`blockchain::parser::chain::ChainStorage`] and [`blockchain::parser::BlockchainParser`], and hands
//! each one to a [`callbacks::Callback`] of its own.

#[macro_use]
extern crate log;

pub mod blockchain;
pub mod callbacks;
pub mod common;

use std::fmt;
use std::path::PathBuf;

use crate::blockchain::parser::types::CoinType;
use crate::callbacks::Callback;
use crate::common::Result;

/// The heights a run parses, from `start` to `end`, both included. `end` of `None` means the tip.
#[derive(Copy, Clone, PartialEq, Debug)]
pub struct BlockHeightRange {
    start: u64,
    end: Option<u64>,
}

impl BlockHeightRange {
    pub fn new(start: u64, end: Option<u64>) -> Result<Self> {
        if end.is_some() && start >= end.unwrap() {
            return Err("--start value must be lower than --end value".into());
        }
        Ok(Self { start, end })
    }

    pub fn is_default(&self) -> bool {
        self.start == 0 && self.end.is_none()
    }
}

impl fmt::Display for BlockHeightRange {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let end = match self.end {
            Some(e) => e.to_string(),
            None => String::from("HEAD"),
        };
        write!(f, "{}..{}", self.start, end)
    }
}

/// Everything a run needs: which chain, where its `blk` files are, what to do with each block, and what to verify.
pub struct ParserOptions {
    /// Gets called for each block, in order. See [`callbacks`].
    pub callback: Box<dyn Callback>,
    /// The coin: its network magic, address versions and whether it uses AuxPoW.
    pub coin: CoinType,
    /// Check the chain index and each block's merkle root, and refuse what does not match.
    pub verify: bool,
    /// The directory holding `blk*.dat` and the `index` leveldb.
    pub blockchain_dir: PathBuf,
    /// Verbosity: 0 = Error, 1 = Info, 2 = Debug, 3+ = Trace.
    pub log_level_filter: log::LevelFilter,
    /// The heights to parse.
    pub range: BlockHeightRange,
}
