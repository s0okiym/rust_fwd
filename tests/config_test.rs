use std::io::Write;

use forward::config::{build_config, Cli};
use clap::Parser;

#[test]
fn test_config_file_loading() {
    let mut tmpfile = std::env::temp_dir();
    tmpfile.push("forward_test_config.toml");
    {
        let mut f = std::fs::File::create(&tmpfile).unwrap();
        write!(
            f,
            r#"
local = "127.0.0.1:8888"
remote = "192.168.1.1:80"
allow_list = ["10.0.0.0/8", "127.0.0.1"]
deny_list = ["10.0.0.1"]
"#
        )
        .unwrap();
    }

    let args = vec!["forward", "--config", tmpfile.to_str().unwrap()];
    let cli = Cli::parse_from(args);
    let cfg = build_config(cli).unwrap();

    assert_eq!(cfg.local.to_string(), "127.0.0.1:8888");
    assert_eq!(cfg.remote.to_string(), "192.168.1.1:80");
    assert_eq!(cfg.allow_nets.len(), 2);
    assert_eq!(cfg.deny_nets.len(), 1);

    std::fs::remove_file(&tmpfile).unwrap();
}

#[test]
fn test_cli_override_config() {
    let mut tmpfile = std::env::temp_dir();
    tmpfile.push("forward_test_config2.toml");
    {
        let mut f = std::fs::File::create(&tmpfile).unwrap();
        write!(
            f,
            r#"
local = "127.0.0.1:8888"
remote = "192.168.1.1:80"
allow_list = ["10.0.0.0/8"]
deny_list = ["10.0.0.1"]
"#
        )
        .unwrap();
    }

    let args = vec![
        "forward",
        "--config",
        tmpfile.to_str().unwrap(),
        "--local",
        "0.0.0.0:9999",
        "--allow-list",
        "127.0.0.1",
    ];

    let cli = Cli::parse_from(args);
    let cfg = build_config(cli).unwrap();

    assert_eq!(cfg.local.to_string(), "0.0.0.0:9999");
    assert_eq!(cfg.remote.to_string(), "192.168.1.1:80"); // from config
    assert_eq!(cfg.allow_nets.len(), 1);
    assert!(cfg.allow_nets.iter().any(|n| n.to_string() == "127.0.0.1/32"));
    assert_eq!(cfg.deny_nets.len(), 1);

    std::fs::remove_file(&tmpfile).unwrap();
}

#[test]
fn test_invalid_config_file() {
    let mut tmpfile = std::env::temp_dir();
    tmpfile.push("forward_test_config_invalid.toml");
    {
        let mut f = std::fs::File::create(&tmpfile).unwrap();
        write!(f, r#"not_valid_toml [[[
"#).unwrap();
    }

    let args = vec!["forward", "--config", tmpfile.to_str().unwrap()];
    let cli = Cli::parse_from(args);
    assert!(build_config(cli).is_err());

    std::fs::remove_file(&tmpfile).unwrap();
}
