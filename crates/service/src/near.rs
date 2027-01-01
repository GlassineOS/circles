// SPDX-License-Identifier: GPL-2.0-or-later
//! Which addresses are near (section 1), and when the network or the device's sleep changed.

use circles_core::Ends;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

/// This device's own IPv4 networks: address and mask.
pub fn networks() -> Vec<(Ipv4Addr, Ipv4Addr)> {
    let mut v = vec![];
    // SAFETY: the list is the system's until it is freed below, and every pointer is checked.
    unsafe {
        let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut list) != 0 {
            return v;
        }
        let mut p = list;
        while !p.is_null() {
            let i = &*p;
            p = i.ifa_next;
            if i.ifa_addr.is_null() || i.ifa_netmask.is_null() || (*i.ifa_addr).sa_family as i32 != libc::AF_INET {
                continue;
            }
            let flags = i.ifa_flags as i32;
            if flags & (libc::IFF_LOOPBACK | libc::IFF_POINTOPOINT) != 0 || flags & libc::IFF_UP == 0 {
                continue;
            }
            let ip = |a: *const libc::sockaddr| {
                let a = std::ptr::read_unaligned(a as *const libc::sockaddr_in);
                Ipv4Addr::from(u32::from_be(a.sin_addr.s_addr))
            };
            v.push((ip(i.ifa_addr), ip(i.ifa_netmask)));
        }
        libc::freeifaddrs(list);
    }
    v
}

fn in_one(ip: Ipv4Addr, nets: &[(Ipv4Addr, Ipv4Addr)]) -> bool {
    let n = u32::from(ip);
    let fits = |(mine, mask): &(Ipv4Addr, Ipv4Addr)| {
        let (mine, mask) = (u32::from(*mine), u32::from(*mask));
        mask != 0 && mask < !1 && n & mask == mine & mask && n & !mask != 0 && n & !mask != !mask
    };
    !ip.is_loopback() && !ip.is_multicast() && nets.iter().all(|(mine, _)| *mine != ip) && nets.iter().any(fits)
}

/// Is this another device on a network this one is directly in? An announcement can name any
/// address, also one on the internet.
pub fn near(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V4(ip) if in_one(ip, &networks()))
}

pub fn ends(seeker: SocketAddr, announcer: SocketAddr) -> Option<Ends> {
    match (seeker.ip(), announcer.ip()) {
        (IpAddr::V4(a), IpAddr::V4(b)) => [a.octets(), b.octets()].concat().try_into().ok(),
        _ => None,
    }
}

/// Changes with the network: own addresses and gateways. `None` without a network.
pub fn fingerprint() -> Option<String> {
    let mut n = networks();
    if n.is_empty() {
        return None;
    }
    n.sort();
    let routes = std::fs::read_to_string("/proc/net/route").unwrap_or_default();
    let mut gates: Vec<_> = routes
        .lines()
        .skip(1)
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            let (name, to, gate) = (w.next()?, w.next()?, w.next()?);
            (to == "00000000").then(|| format!("{name} {gate}"))
        })
        .collect();
    gates.sort();
    Some(format!("{n:?} {gates:?}"))
}

fn clock(id: libc::clockid_t) -> u64 {
    // SAFETY: the call fills the struct it is given.
    unsafe {
        let mut t: libc::timespec = std::mem::zeroed();
        libc::clock_gettime(id, &mut t);
        t.tv_sec as u64
    }
}

/// Seconds since the device started, sleep included.
pub fn since_start() -> u64 {
    clock(libc::CLOCK_BOOTTIME)
}

/// How long the device has slept since it started.
pub fn slept() -> u64 {
    since_start().saturating_sub(clock(libc::CLOCK_MONOTONIC))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_other_devices_on_our_networks() {
        let ip = |s: &str| s.parse::<Ipv4Addr>().unwrap();
        let nets = [(ip("192.168.1.5"), ip("255.255.255.0")), (ip("10.1.2.3"), ip("255.255.0.0"))];
        for a in ["192.168.1.6", "10.1.9.9"] {
            assert!(in_one(ip(a), &nets), "{a}");
        }
        for a in [
            "192.168.1.5",
            "192.168.1.0",
            "192.168.1.255",
            "192.168.2.1",
            "8.8.8.8",
            "127.0.0.1",
            "224.0.0.251",
            "0.0.0.0",
        ] {
            assert!(!in_one(ip(a), &nets), "{a}");
        }
        assert!(!in_one(ip("8.8.8.8"), &[(ip("10.0.0.1"), ip("0.0.0.0"))]));
        assert!(!near("::1".parse().unwrap()));
    }
}
