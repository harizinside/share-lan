//! Picks which local IP to advertise in the QR code and banner.
//!
//! Several interfaces can be present at once (VPN, Docker, Tailscale, ...), so every
//! candidate is scored and the one matching the default route wins.

use std::net::{IpAddr, Ipv4Addr, ToSocketAddrs, UdpSocket};

#[derive(Debug, Clone)]
pub struct Addr {
    pub ip: String,
    pub iface: String,
    pub score: i32,
}

fn is_vpnish(iface: &str) -> bool {
    const NAMES: [&str; 10] = [
        "utun", "tun", "tap", "ppp", "ipsec", "awdl", "llw", "bridge", "docker", "vboxnet",
    ];
    NAMES.iter().any(|n| iface.starts_with(n)) || iface.starts_with("vmnet")
}

fn is_wired(iface: &str) -> bool {
    iface.starts_with("en")
        || iface.starts_with("eth")
        || iface.starts_with("wl")
        || iface.starts_with("wlan")
}

fn is_private(ip: Ipv4Addr) -> bool {
    ip.is_private() || ip.octets()[0] == 100 && ip.octets()[1] >= 64 && ip.octets()[1] <= 127
}

fn score(ip: Ipv4Addr, iface: &str, is_route: bool) -> i32 {
    if ip.is_loopback() || ip.is_link_local() {
        return -999;
    }
    let mut s = 0;
    let o = ip.octets();
    if o[0] == 192 && o[1] == 168 {
        s += 100;
    } else if o[0] == 10 {
        s += 90;
    } else if is_private(ip) {
        s += 80;
    } else {
        s -= 40;
    }
    if !iface.is_empty() && is_vpnish(iface) {
        s -= 70;
    } else if !iface.is_empty() && is_wired(iface) {
        s += 20;
    }
    if is_route {
        s += 25;
    }
    s
}

/// The IP the routing table would use for outbound traffic. No packet is sent.
fn route_ip() -> Option<String> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(v4) => Some(v4.to_string()),
        IpAddr::V6(v6) => Some(v6.to_string()),
    }
}

fn interface_addrs() -> Vec<(String, String)> {
    let Ok(list) = if_addrs::get_if_addrs() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for iface in list {
        let (ip, name) = match iface.addr {
            if_addrs::IfAddr::V4(v4) => (v4.ip.to_string(), iface.name.clone()),
            if_addrs::IfAddr::V6(v6) => (v6.ip.to_string(), iface.name.clone()),
        };
        out.push((ip, name));
    }
    out
}

/// `[(ip, iface, score)]` sorted from most to least likely to be the right one.
pub fn find_addresses() -> Vec<Addr> {
    let route = route_ip();
    let mut seen: Vec<(String, String)> = Vec::new();
    for (ip, iface) in interface_addrs() {
        if !seen.iter().any(|(known, _)| *known == ip) {
            seen.push((ip, iface));
        }
    }
    if let Some(route) = &route {
        if !seen.iter().any(|(known, _)| known == route) {
            seen.push((route.clone(), String::new()));
        }
    }
    if seen.is_empty() {
        if let Ok(addrs) = (hostname().as_str(), 0u16).to_socket_addrs() {
            for addr in addrs {
                if let IpAddr::V4(v4) = addr.ip() {
                    seen.push((v4.to_string(), String::new()));
                }
            }
        }
    }
    let mut out: Vec<Addr> = seen
        .into_iter()
        .filter_map(|(ip, iface)| {
            let v4: Ipv4Addr = ip.parse().ok()?;
            let is_route = route.as_deref() == Some(ip.as_str());
            let sc = score(v4, &iface, is_route);
            if sc <= -900 {
                return None;
            }
            Some(Addr {
                ip,
                iface,
                score: sc,
            })
        })
        .collect();
    out.sort_by_key(|a| std::cmp::Reverse(a.score));
    out
}

/// `http://<hostname>.local:<port>`, when that name actually resolves.
pub fn local_hostname(port: u16) -> Option<String> {
    let mut name = hostname();
    if name.is_empty() {
        return None;
    }
    if !name.ends_with(".local") {
        name.push_str(".local");
    }
    let resolved = (name.as_str(), port).to_socket_addrs().ok()?;
    let found = resolved
        .into_iter()
        .any(|addr| matches!(addr.ip(), IpAddr::V4(_)));
    if found {
        Some(format!("http://{name}:{port}"))
    } else {
        None
    }
}

/// This machine's name. Shells rarely export `HOSTNAME`, so ask the system.
#[cfg(unix)]
pub fn hostname() -> String {
    let mut buf = [0u8; 256];
    // SAFETY: the buffer is valid for its length; the last byte is never handed out, so
    // the name is always NUL-terminated.
    let ok = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len() - 1) } == 0;
    if !ok {
        return String::new();
    }
    let end = buf.iter().position(|b| *b == 0).unwrap_or(0);
    String::from_utf8_lossy(&buf[..end]).into_owned()
}

#[cfg(not(unix))]
pub fn hostname() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_ranges_score_higher_than_public_ones() {
        let lan = score(Ipv4Addr::new(192, 168, 1, 10), "en0", false);
        let pub_ip = score(Ipv4Addr::new(8, 8, 8, 8), "en0", false);
        assert!(lan > pub_ip);
    }

    #[test]
    fn vpn_interfaces_are_penalised() {
        let plain = score(Ipv4Addr::new(192, 168, 1, 10), "en0", false);
        let vpn = score(Ipv4Addr::new(192, 168, 1, 10), "utun3", false);
        assert!(plain > vpn);
    }

    #[test]
    fn the_hostname_is_known_without_a_shell_variable() {
        assert!(!hostname().is_empty());
    }

    #[test]
    fn loopback_and_link_local_are_dropped() {
        assert!(score(Ipv4Addr::LOCALHOST, "lo0", false) <= -900);
        assert!(score(Ipv4Addr::new(169, 254, 1, 1), "en0", false) <= -900);
    }
}
