use clap::{Arg, Command};
use std::path::PathBuf;
use std::process;

use rusty_blockparser::blockchain::parser::chain::ChainStorage;
use rusty_blockparser::blockchain::parser::types::{Bitcoin, CoinType};
use rusty_blockparser::blockchain::parser::BlockchainParser;
use rusty_blockparser::callbacks::balances::Balances;
use rusty_blockparser::callbacks::csvdump::CsvDump;
use rusty_blockparser::callbacks::opreturn::OpReturn;
use rusty_blockparser::callbacks::simplestats::SimpleStats;
use rusty_blockparser::callbacks::unspentcsvdump::UnspentCsvDump;
use rusty_blockparser::callbacks::Callback;
use rusty_blockparser::common::logger::SimpleLogger;
use rusty_blockparser::common::{utils, Result};
use rusty_blockparser::{BlockHeightRange, ParserOptions};

#[macro_use]
extern crate clap;
#[macro_use]
extern crate log;

fn command() -> Command {
    let coins = [
        "bitcoin",
        "testnet3",
        "namecoin",
        "litecoin",
        "dogecoin",
        "myriadcoin",
        "unobtanium",
        "noteblockchain",
    ];
    Command::new("rusty-blockparser")
    .version(crate_version!())
    // Add flags
    .arg(Arg::new("verify")
        .long("verify")
        .action(clap::ArgAction::SetTrue)
        .value_parser(clap::value_parser!(bool))
        .help("Verifies merkle roots and block hashes"))
    .arg(Arg::new("verbosity")
        .short('v')
        .action(clap::ArgAction::Count)
        .help("Increases verbosity level. Info=0, Debug=1, Trace=2 (default: 0)"))
    // Add options
    .arg(Arg::new("coin")
        .short('c')
        .long("coin")
        .value_name("NAME")
        .value_parser(clap::builder::PossibleValuesParser::new(coins))
        .help("Specify blockchain coin (default: bitcoin)"))
    .arg(Arg::new("blockchain-dir")
        .short('d')
        .long("blockchain-dir")
        .help("Sets blockchain directory which contains blk.dat files (default: ~/.bitcoin/blocks)"))
    .arg(Arg::new("start")
        .short('s')
        .long("start")
        .value_name("HEIGHT")
        .value_parser(clap::value_parser!(u64))
        .help("Specify starting block for parsing (inclusive)"))
    .arg(Arg::new("end")
        .short('e')
        .long("end")
        .value_name("HEIGHT")
        .value_parser(clap::value_parser!(u64))
        .help("Specify last block for parsing (inclusive) (default: all known blocks)"))
    // Add callbacks
    .subcommand(UnspentCsvDump::build_subcommand())
    .subcommand(CsvDump::build_subcommand())
    .subcommand(SimpleStats::build_subcommand())
    .subcommand(Balances::build_subcommand())
    .subcommand(OpReturn::build_subcommand())
}

fn main() {
    let options = match parse_args(command().get_matches()) {
        Ok(o) => o,
        Err(desc) => {
            // Init logger to print outstanding error message
            SimpleLogger::init(log::LevelFilter::Debug).unwrap();
            error!(target: "main", "{}", desc);
            process::exit(1);
        }
    };

    // Apply log filter based on verbosity
    let log_level = options.log_level_filter;
    SimpleLogger::init(log_level).expect("Unable to initialize logger!");
    info!(target: "main", "Starting rusty-blockparser v{} ...", env!("CARGO_PKG_VERSION"));
    debug!(target: "main", "Using log level {}", log_level);
    if options.verify {
        info!(target: "main", "Configured to verify merkle roots and block hashes");
    }

    if !options.blockchain_dir.exists() {
        error!(
            target: "main",
            "Blockchain directory '{}' does not exist!",
            options.blockchain_dir.display()
        );
        process::exit(1);
    }

    let chain_storage = match ChainStorage::new(&options) {
        Ok(storage) => storage,
        Err(e) => {
            error!(
                target: "main",
                "Cannot load blockchain data from: '{}'. {}",
                options.blockchain_dir.display(),
                e
            );
            process::exit(1);
        }
    };

    let mut parser = BlockchainParser::new(options, chain_storage);
    match parser.start() {
        Ok(_) => info!(target: "main", "Fin."),
        Err(why) => {
            error!("{}", why);
            process::exit(1);
        }
    }
}

/// Parses args or panics if some requirements are not met.
fn parse_args(matches: clap::ArgMatches) -> Result<ParserOptions> {
    let verify = matches.get_flag("verify");
    let log_level_filter = match matches.get_count("verbosity") {
        0 => log::LevelFilter::Info,
        1 => log::LevelFilter::Debug,
        _ => log::LevelFilter::Trace,
    };

    let coin = matches
        .get_one::<String>("coin")
        .map_or_else(|| CoinType::from(Bitcoin), |v| v.parse().unwrap());
    let blockchain_dir = match matches.get_one::<String>("blockchain-dir") {
        Some(p) => PathBuf::from(p),
        None => utils::get_absolute_blockchain_dir(&coin),
    };
    let start = matches.get_one::<u64>("start").copied().unwrap_or(0);
    let end = matches.get_one::<u64>("end").copied();
    let range = BlockHeightRange::new(start, end)?;

    let callback: Box<dyn Callback> = match matches.subcommand() {
        Some(("simplestats", matches)) => Box::new(SimpleStats::new(matches)?),
        Some(("csvdump", matches)) => Box::new(CsvDump::new(matches)?),
        Some(("unspentcsvdump", matches)) => Box::new(UnspentCsvDump::new(matches)?),
        Some(("balances", matches)) => Box::new(Balances::new(matches)?),
        Some(("opreturn", matches)) => Box::new(OpReturn::new(matches)?),
        _ => {
            clap::error::Error::<clap::error::DefaultFormatter>::raw(
                clap::error::ErrorKind::MissingSubcommand,
                "error: No valid callback specified.\nFor more information try --help",
            )
            .exit();
        }
    };

    let options = ParserOptions {
        coin,
        callback,
        verify,
        blockchain_dir,
        log_level_filter,
        range,
    };
    Ok(options)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_args_subcommand() {
        let tmp_dir = tempfile::tempdir().unwrap();
        parse_args(command().get_matches_from([
            "rusty-blockparser",
            "unspentcsvdump",
            tmp_dir.path().to_str().unwrap(),
        ]))
        .unwrap();
        parse_args(command().get_matches_from([
            "rusty-blockparser",
            "csvdump",
            tmp_dir.path().to_str().unwrap(),
        ]))
        .unwrap();
        parse_args(command().get_matches_from(["rusty-blockparser", "simplestats"])).unwrap();
        parse_args(command().get_matches_from([
            "rusty-blockparser",
            "balances",
            tmp_dir.path().to_str().unwrap(),
        ]))
        .unwrap();
        parse_args(command().get_matches_from(["rusty-blockparser", "opreturn"])).unwrap();
    }

    #[test]
    fn test_args_coin() {
        let args = ["rusty-blockparser", "simplestats"];
        let options = parse_args(command().get_matches_from(args)).unwrap();
        assert_eq!(options.coin.name, "Bitcoin");

        let args = ["rusty-blockparser", "-c", "testnet3", "simplestats"];
        let options = parse_args(command().get_matches_from(args)).unwrap();
        assert_eq!(options.coin.name, "TestNet3");

        let args = ["rusty-blockparser", "--coin", "namecoin", "simplestats"];
        let options = parse_args(command().get_matches_from(args)).unwrap();
        assert_eq!(options.coin.name, "Namecoin");
    }

    #[test]
    fn test_args_verify() {
        let args = ["rusty-blockparser", "simplestats"];
        let options = parse_args(command().get_matches_from(args)).unwrap();
        assert!(!options.verify);

        let args = ["rusty-blockparser", "--verify", "simplestats"];
        let options = parse_args(command().get_matches_from(args)).unwrap();
        assert!(options.verify);
    }

    #[test]
    fn test_args_blockchain_dir() {
        let args = ["rusty-blockparser", "simplestats"];
        let options = parse_args(command().get_matches_from(args)).unwrap();
        let bitcoin: rusty_blockparser::blockchain::parser::types::CoinType = "bitcoin".parse().unwrap();
        assert_eq!(
            options.blockchain_dir,
            utils::get_absolute_blockchain_dir(&bitcoin)
        );

        let args = ["rusty-blockparser", "-d", "foo", "simplestats"];
        let options = parse_args(command().get_matches_from(args)).unwrap();
        assert_eq!(options.blockchain_dir.to_str().unwrap(), "foo");

        let args = [
            "rusty-blockparser",
            "--blockchain-dir",
            "foo",
            "simplestats",
        ];
        let options = parse_args(command().get_matches_from(args)).unwrap();
        assert_eq!(options.blockchain_dir.to_str().unwrap(), "foo");
    }

    #[test]
    fn test_args_log_level() {
        let args = ["rusty-blockparser", "simplestats"];
        let options = parse_args(command().get_matches_from(args)).unwrap();
        assert_eq!(options.log_level_filter, log::LevelFilter::Info,);

        let args = ["rusty-blockparser", "-v", "simplestats"];
        let options = parse_args(command().get_matches_from(args)).unwrap();
        assert_eq!(options.log_level_filter, log::LevelFilter::Debug,);

        let args = ["rusty-blockparser", "-vv", "simplestats"];
        let options = parse_args(command().get_matches_from(args)).unwrap();
        assert_eq!(options.log_level_filter, log::LevelFilter::Trace,);

        let args = ["rusty-blockparser", "-vvv", "simplestats"];
        let options = parse_args(command().get_matches_from(args)).unwrap();
        assert_eq!(options.log_level_filter, log::LevelFilter::Trace,);
    }

    #[test]
    fn test_args_start() {
        let args = ["rusty-blockparser", "simplestats"];
        let options = parse_args(command().get_matches_from(args)).unwrap();
        assert_eq!(
            options.range,
            BlockHeightRange::new(0, None).unwrap()
        );

        let args = ["rusty-blockparser", "-s", "10", "simplestats"];
        let options = parse_args(command().get_matches_from(args)).unwrap();
        assert_eq!(
            options.range,
            BlockHeightRange::new(10, None).unwrap()
        );

        let args = ["rusty-blockparser", "--start", "10", "simplestats"];
        let options = parse_args(command().get_matches_from(args)).unwrap();
        assert_eq!(
            options.range,
            BlockHeightRange::new(10, None).unwrap()
        );
    }

    #[test]
    fn test_args_end() {
        let args = ["rusty-blockparser", "-e", "10", "simplestats"];
        let options = parse_args(command().get_matches_from(args)).unwrap();
        assert_eq!(
            options.range,
            BlockHeightRange::new(0, Some(10)).unwrap()
        );

        let args = ["rusty-blockparser", "--end", "10", "simplestats"];
        let options = parse_args(command().get_matches_from(args)).unwrap();
        assert_eq!(
            options.range,
            BlockHeightRange::new(0, Some(10)).unwrap()
        );
    }

    #[test]
    fn test_args_start_and_end() {
        let args = ["rusty-blockparser", "-s", "1", "-e", "2", "simplestats"];
        let options = parse_args(command().get_matches_from(args)).unwrap();
        assert_eq!(
            options.range,
            BlockHeightRange::new(1, Some(2)).unwrap()
        );

        let args = ["rusty-blockparser", "-s", "2", "-e", "1", "simplestats"];
        assert!(parse_args(command().get_matches_from(args)).is_err());
    }
}
