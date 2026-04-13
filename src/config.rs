use clap::Parser;
use ipnet::IpNet;
use serde::Deserialize;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;

#[derive(Parser, Debug, Clone)]
#[command(
    name = "forward",
    about = "A high-performance TCP port forwarder supporting IPv4/IPv6 dual-stack and ACL",
    long_about = None
)]
pub struct Cli {
    /// Local bind address, e.g. 0.0.0.0:8443 or [::]:8443
    #[arg(short, long, value_name = "ADDR")]
    pub local: Option<SocketAddr>,

    /// Remote target address, e.g. 192.168.1.1:443 or [2001:db8::1]:443
    #[arg(short, long, value_name = "ADDR")]
    pub remote: Option<SocketAddr>,

    /// Allowed source IP/CIDR list (comma separated)
    #[arg(short = 'a', long, value_name = "IPS", num_args = 1.., value_delimiter = ',')]
    pub allow_list: Vec<String>,

    /// Denied source IP/CIDR list (comma separated)
    #[arg(short = 'd', long, value_name = "IPS", num_args = 1.., value_delimiter = ',')]
    pub deny_list: Vec<String>,

    /// Path to configuration file in TOML format
    #[arg(short, long, value_name = "FILE")]
    pub config: Option<PathBuf>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FileConfig {
    pub local: Option<String>,
    pub remote: Option<String>,
    pub allow_list: Option<Vec<String>>,
    pub deny_list: Option<Vec<String>>,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub local: SocketAddr,
    pub remote: SocketAddr,
    pub allow_nets: Vec<IpNet>,
    pub deny_nets: Vec<IpNet>,
}

fn parse_nets(raw: &[String]) -> Result<Vec<IpNet>, String> {
    raw.iter()
        .map(|s| s.parse::<IpNet>().or_else(|_| {
            s.parse::<IpAddr>()
                .map(|ip| IpNet::from(ip))
                .map_err(|e| format!("invalid IP/CIDR '{}': {}", s, e))
        }))
        .collect::<Result<Vec<_>, _>>()
}

pub fn build_config(cli: Cli) -> Result<Config, Box<dyn std::error::Error>> {
    let mut file_cfg: Option<FileConfig> = None;
    if let Some(path) = &cli.config {
        let content = std::fs::read_to_string(path)
            .map_err(|e| format!("failed to read config file {:?}: {}", path, e))?;
        file_cfg = Some(
            toml::from_str(&content)
                .map_err(|e| format!("failed to parse config file: {}", e))?,
        );
    }

    let local: SocketAddr = cli
        .local
        .or_else(|| {
            file_cfg.as_ref().and_then(|f| {
                f.local.as_ref().and_then(|s| s.parse().ok())
            })
        })
        .unwrap_or_else(|| "[::]:8443".parse().unwrap());

    let remote: SocketAddr = cli
        .remote
        .or_else(|| {
            file_cfg.as_ref().and_then(|f| {
                f.remote.as_ref().and_then(|s| s.parse().ok())
            })
        })
        .ok_or("remote address is required (via --remote or config file)")?;

    let mut allow_raw = cli.allow_list.clone();
    if allow_raw.is_empty() {
        if let Some(ref f) = file_cfg {
            if let Some(ref list) = f.allow_list {
                allow_raw = list.clone();
            }
        }
    }

    let mut deny_raw = cli.deny_list.clone();
    if deny_raw.is_empty() {
        if let Some(ref f) = file_cfg {
            if let Some(ref list) = f.deny_list {
                deny_raw = list.clone();
            }
        }
    }

    let allow_nets = parse_nets(&allow_raw)?;
    let deny_nets = parse_nets(&deny_raw)?;

    Ok(Config {
        local,
        remote,
        allow_nets,
        deny_nets,
    })
}

pub fn load_config() -> Result<Config, Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    build_config(cli)
}

fn normalize_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                IpAddr::V4(v4)
            } else {
                IpAddr::V6(v6)
            }
        }
        other => other,
    }
}

pub fn check_acl(ip: IpAddr, allow_nets: &[IpNet], deny_nets: &[IpNet]) -> bool {
    let ip = normalize_ip(ip);
    // deny list takes precedence
    if deny_nets.iter().any(|net| net.contains(&ip)) {
        return false;
    }
    // if allow list is not empty, only allow IPs in the list
    if !allow_nets.is_empty() && !allow_nets.iter().any(|net| net.contains(&ip)) {
        return false;
    }
    true
}
