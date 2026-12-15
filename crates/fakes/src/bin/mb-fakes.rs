//! `mb-fakes`: runs the fake CoinGecko (REST and stream) and Jupiter servers
//! until killed, for a brain in another process or container
//! (scripts/judge-check.sh). Prints one JSON line with their addresses:
//! `{"coingecko": …, "coingecko_ws": …, "jupiter": …}`.
//!
//! They listen on 127.0.0.1 unless `--bind <ip>` (or `MB_FAKES_BIND`) says
//! otherwise: on Linux a container reaches the host at the Docker bridge's
//! address, so judge-check.sh binds there. The addresses printed name the
//! bound address (127.0.0.1 for 0.0.0.0).
//!
//! The market is the fixture pool the smoke run uses. No Solana: the brain
//! it serves runs as one without a Solana RPC key.

use std::net::{IpAddr, Ipv4Addr};

use mb_fakes::{FakeCoinGecko, FakeJupiter, fixtures as fx};

/// The address to listen on: `--bind <ip>` or `--bind=<ip>`, else
/// `MB_FAKES_BIND`, else 127.0.0.1.
fn bind_addr(
    args: impl IntoIterator<Item = String>,
    env: Option<String>,
) -> Result<IpAddr, String> {
    let mut args = args.into_iter();
    let mut given = None;
    while let Some(a) = args.next() {
        if a == "--bind" {
            given = Some(args.next().ok_or("--bind needs an address")?);
        } else if let Some(v) = a.strip_prefix("--bind=") {
            given = Some(v.to_string());
        } else {
            return Err(format!(
                "unknown argument {a} (usage: mb-fakes [--bind <ip>])"
            ));
        }
    }
    match given.or(env.filter(|v| !v.trim().is_empty())) {
        None => Ok(IpAddr::V4(Ipv4Addr::LOCALHOST)),
        Some(v) => v
            .trim()
            .parse()
            .map_err(|_| format!("not an IP address to bind: {v}")),
    }
}

fn main() {
    let ip = match bind_addr(
        std::env::args().skip(1),
        std::env::var("MB_FAKES_BIND").ok(),
    ) {
        Ok(ip) => ip,
        Err(e) => {
            eprintln!("mb-fakes: {e}");
            std::process::exit(2);
        }
    };
    let cg = FakeCoinGecko::start_on(fx::megafilter_one_pool(), None, ip);
    let jup = FakeJupiter::start_on(150.0, ip);
    println!(
        "{}",
        serde_json::json!({
            "coingecko": cg.url,
            "coingecko_ws": cg.ws_url,
            "jupiter": jup.url,
        })
    );
    loop {
        std::thread::park();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    /// Review 20261208-114631 (F19): the bind address is 127.0.0.1 unless
    /// given, by flag (first) or environment.
    #[test]
    fn the_bind_address_defaults_to_localhost() {
        let local: IpAddr = "127.0.0.1".parse().unwrap();
        assert_eq!(bind_addr(args(&[]), None), Ok(local));
        assert_eq!(bind_addr(args(&[]), Some(" ".into())), Ok(local));
        assert_eq!(
            bind_addr(args(&["--bind", "172.17.0.1"]), None),
            Ok("172.17.0.1".parse().unwrap())
        );
        assert_eq!(
            bind_addr(args(&["--bind=0.0.0.0"]), Some("10.0.0.1".into())),
            Ok("0.0.0.0".parse().unwrap())
        );
        assert_eq!(
            bind_addr(args(&[]), Some("10.0.0.1".into())),
            Ok("10.0.0.1".parse().unwrap())
        );
        assert!(bind_addr(args(&["--bind"]), None).is_err());
        assert!(bind_addr(args(&["--bind", "nowhere"]), None).is_err());
        assert!(bind_addr(args(&["--port", "1"]), None).is_err());
    }

    /// Bound to every interface, the servers answer on 127.0.0.1 and the
    /// URLs name it.
    #[test]
    fn bound_everywhere_the_urls_name_localhost() {
        let jup = FakeJupiter::start_on(150.0, "0.0.0.0".parse().unwrap());
        assert!(jup.url.starts_with("http://127.0.0.1:"), "{}", jup.url);
        let port = jup.url.rsplit(':').next().unwrap().parse::<u16>().unwrap();
        std::net::TcpStream::connect(("127.0.0.1", port)).expect("reachable");
    }
}
