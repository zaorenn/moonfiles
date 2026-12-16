//! Ethernet-first local network interface ranking for maximum multi-gigabit LAN speed.
//!
//! When two computers are connected via an Ethernet cable (either through a 1G/2.5G/5G/10G switch
//! or directly PC-to-PC using link-local `169.254.x.x`), this module guarantees that the wired
//! Ethernet route is ALWAYS tried before Wi-Fi and virtual/VPN adapters.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use crate::LinkKind;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalIf {
    pub ip: Ipv4Addr,
    pub prefix_len: u8,
    pub kind: LinkKind,
    /// Link speed in Mbit/s (e.g. 1000, 2500, 5000, 10000).
    pub mbps: u32,
    pub virtual_adapter: bool,
}

fn is_apipa(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    o[0] == 169 && o[1] == 254
}

fn is_cgnat(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    o[0] == 100 && (64..=127).contains(&o[1])
}

fn same_subnet(a: Ipv4Addr, b: Ipv4Addr, prefix_len: u8) -> bool {
    if prefix_len == 0 {
        return false;
    }
    let shift = 32u32.saturating_sub(u32::from(prefix_len.min(32)));
    let mask = if shift >= 32 { 0 } else { !0u32 << shift };
    (u32::from(a) & mask) == (u32::from(b) & mask)
}

/// Returns `(tier, reverse_mbps, is_ipv6)` — lower tuple sorts first (preferred route).
fn score_addr(addr: IpAddr, local: &[LocalIf]) -> (u8, u32, bool) {
    let IpAddr::V4(v4) = addr else {
        return (5, u32::MAX, true);
    };
    if v4.is_loopback() {
        return (0, 0, false);
    }

    // Check matching physical wired Ethernet subnet first (10G > 5G > 2.5G > 1G > 100M).
    let mut best_eth: Option<u32> = None;
    let mut has_eth_apipa = false;
    let mut best_wifi: Option<u32> = None;
    let mut is_virtual_match = false;

    for lif in local {
        if lif.virtual_adapter {
            if same_subnet(lif.ip, v4, lif.prefix_len) {
                is_virtual_match = true;
            }
            continue;
        }
        if lif.kind == LinkKind::Ethernet && is_apipa(lif.ip) {
            has_eth_apipa = true;
        }
        if same_subnet(lif.ip, v4, lif.prefix_len) {
            match lif.kind {
                LinkKind::Ethernet => {
                    best_eth = Some(best_eth.map_or(lif.mbps, |m| m.max(lif.mbps)));
                }
                LinkKind::Wifi => {
                    best_wifi = Some(best_wifi.map_or(lif.mbps, |m| m.max(lif.mbps)));
                }
                _ => {}
            }
        }
    }

    if let Some(mbps) = best_eth {
        return (0, u32::MAX - mbps, false);
    }
    if is_apipa(v4) && has_eth_apipa {
        // Direct PC-to-PC Ethernet cable without a router/DHCP server.
        let top_eth = local
            .iter()
            .filter(|l| !l.virtual_adapter && l.kind == LinkKind::Ethernet)
            .map(|l| l.mbps)
            .max()
            .unwrap_or(1000);
        return (1, u32::MAX - top_eth, false);
    }
    if let Some(mbps) = best_wifi {
        return (2, u32::MAX - mbps, false);
    }
    if is_virtual_match || is_cgnat(v4) {
        return (6, u32::MAX, false);
    }
    if v4.is_private() {
        return (3, u32::MAX, false);
    }
    (4, u32::MAX, false)
}

/// Sorts peer IP addresses so wired physical Ethernet (fastest link first, including direct
/// `169.254.x.x` cable links) always beats Wi-Fi, IPv6, and virtual/VPN tunnels.
pub fn rank_ips(addrs: &[IpAddr], local: &[LocalIf]) -> Vec<IpAddr> {
    let mut out = addrs.to_vec();
    out.sort_by_key(|&a| score_addr(a, local));
    out
}

pub fn rank_socket_addrs(addrs: &[SocketAddr]) -> Vec<SocketAddr> {
    let local = local_interfaces();
    let mut out = addrs.to_vec();
    out.sort_by_key(|a| score_addr(a.ip(), &local));
    out
}

/// Returns the fastest active physical network link (always preferring Ethernet over Wi-Fi).
pub fn best_local_link() -> Option<(LinkKind, u32)> {
    let local = local_interfaces();
    if let Some(mbps) = local
        .iter()
        .filter(|l| !l.virtual_adapter && l.kind == LinkKind::Ethernet && l.mbps > 0)
        .map(|l| l.mbps)
        .max()
    {
        return Some((LinkKind::Ethernet, mbps));
    }
    if let Some(mbps) = local
        .iter()
        .filter(|l| !l.virtual_adapter && l.kind == LinkKind::Wifi && l.mbps > 0)
        .map(|l| l.mbps)
        .max()
    {
        return Some((LinkKind::Wifi, mbps));
    }
    None
}

#[cfg(windows)]
fn is_virtual_desc(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    [
        "virtual",
        "vethernet",
        "hyper-v",
        "wsl",
        "vmware",
        "virtualbox",
        "tailscale",
        "wireguard",
        "zerotier",
        "hamachi",
        "radmin",
        "tap-windows",
        "wintun",
        "openvpn",
        "bluetooth",
        "loopback",
        "npcap",
        "nordlynx",
        "cloudflare",
        "warp",
    ]
    .iter()
    .any(|kw| l.contains(kw))
}

#[cfg(windows)]
pub fn local_interfaces() -> Vec<LocalIf> {
    // Query Windows adapters cleanly via Win32 iphlpapi.dll (zero extra crate dependencies).
    use std::ffi::c_void;

    const AF_INET: u32 = 2;
    const GAA_FLAG_SKIP_ANYCAST: u32 = 0x0002;
    const GAA_FLAG_SKIP_MULTICAST: u32 = 0x0004;
    const GAA_FLAG_SKIP_DNS_SERVER: u32 = 0x0008;
    const ERROR_BUFFER_OVERFLOW: u32 = 111;
    const IF_OPER_STATUS_UP: u32 = 1;
    const IF_TYPE_ETHERNET_CSMACD: u32 = 6;
    const IF_TYPE_IEEE80211: u32 = 71;

    #[repr(C)]
    struct SocketAddress {
        lp_sockaddr: *const SockAddrIn,
        i_sockaddr_length: i32,
    }

    #[repr(C)]
    struct SockAddrIn {
        sin_family: u16,
        sin_port: u16,
        sin_addr: [u8; 4],
        sin_zero: [u8; 8],
    }

    #[repr(C)]
    struct IpAdapterUnicastAddressLh {
        length: u32,
        flags: u32,
        next: *const IpAdapterUnicastAddressLh,
        address: SocketAddress,
        prefix_origin: i32,
        suffix_origin: i32,
        dad_state: i32,
        valid_lifetime: u32,
        preferred_lifetime: u32,
        lease_lifetime: u32,
        on_link_prefix_length: u8,
    }

    #[repr(C)]
    struct IpAdapterAddressesLh {
        length: u32,
        if_index: u32,
        next: *const IpAdapterAddressesLh,
        adapter_name: *const u8,
        first_unicast_address: *const IpAdapterUnicastAddressLh,
        first_anycast_address: *const c_void,
        first_multicast_address: *const c_void,
        first_dns_server_address: *const c_void,
        dns_suffix: *const u16,
        description: *const u16,
        friendly_name: *const u16,
        physical_address: [u8; 8],
        physical_address_length: u32,
        flags: u32,
        mtu: u32,
        if_type: u32,
        oper_status: u32,
        ipv6_if_index: u32,
        zone_indices: [u32; 16],
        first_prefix: *const c_void,
        transmit_link_speed: u64,
        receive_link_speed: u64,
    }

    #[link(name = "iphlpapi")]
    unsafe extern "system" {
        fn GetAdaptersAddresses(
            family: u32,
            flags: u32,
            reserved: *mut c_void,
            adapter_addresses: *mut c_void,
            size_pointer: *mut u32,
        ) -> u32;
    }

    unsafe fn wstr(p: *const u16) -> String {
        if p.is_null() {
            return String::new();
        }
        let mut len = 0usize;
        unsafe {
            while len < 512 && *p.add(len) != 0 {
                len += 1;
            }
            String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
        }
    }

    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size: u32 = 16 * 1024;
    let mut buf = vec![0u8; size as usize];
    for _ in 0..3 {
        let rc = unsafe {
            GetAdaptersAddresses(AF_INET, flags, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut size)
        };
        if rc == 0 {
            break;
        }
        if rc == ERROR_BUFFER_OVERFLOW && size <= 4 * 1024 * 1024 {
            buf.resize(size as usize, 0);
            continue;
        }
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut cur = buf.as_ptr().cast::<IpAdapterAddressesLh>();
    while !cur.is_null() {
        let a = unsafe { &*cur };
        if a.oper_status == IF_OPER_STATUS_UP {
            let desc = unsafe { wstr(a.description) };
            let friendly = unsafe { wstr(a.friendly_name) };
            let virtual_adapter = is_virtual_desc(&desc) || is_virtual_desc(&friendly);
            let kind = match a.if_type {
                IF_TYPE_ETHERNET_CSMACD => LinkKind::Ethernet,
                IF_TYPE_IEEE80211 => LinkKind::Wifi,
                _ => LinkKind::Other,
            };
            let bps = if a.transmit_link_speed == u64::MAX {
                0
            } else {
                a.transmit_link_speed.max(if a.receive_link_speed == u64::MAX { 0 } else { a.receive_link_speed })
            };
            let mbps = ((bps / 1_000_000) as u32).min(1_000_000);

            let mut u = a.first_unicast_address;
            while !u.is_null() {
                let ua = unsafe { &*u };
                if !ua.address.lp_sockaddr.is_null() {
                    let sa = unsafe { &*ua.address.lp_sockaddr };
                    if sa.sin_family as u32 == AF_INET {
                        let ip = Ipv4Addr::from(sa.sin_addr);
                        if !ip.is_loopback() && !ip.is_unspecified() {
                            out.push(LocalIf {
                                ip,
                                prefix_len: ua.on_link_prefix_length,
                                kind,
                                mbps,
                                virtual_adapter,
                            });
                        }
                    }
                }
                u = ua.next;
            }
        }
        cur = a.next;
    }
    out
}

#[cfg(not(windows))]
pub fn local_interfaces() -> Vec<LocalIf> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_fastest_physical_ethernet_over_wifi_and_vpn() {
        let local = vec![
            LocalIf { ip: Ipv4Addr::new(100, 64, 0, 1), prefix_len: 10, kind: LinkKind::Other, mbps: 1000, virtual_adapter: true },
            LocalIf { ip: Ipv4Addr::new(192, 168, 1, 10), prefix_len: 24, kind: LinkKind::Wifi, mbps: 1200, virtual_adapter: false },
            LocalIf { ip: Ipv4Addr::new(10, 0, 0, 10), prefix_len: 24, kind: LinkKind::Ethernet, mbps: 1000, virtual_adapter: false },
            LocalIf { ip: Ipv4Addr::new(10, 0, 10, 10), prefix_len: 24, kind: LinkKind::Ethernet, mbps: 10000, virtual_adapter: false },
        ];
        let vpn: IpAddr = "100.64.0.2".parse().unwrap();
        let wifi: IpAddr = "192.168.1.20".parse().unwrap();
        let eth1g: IpAddr = "10.0.0.20".parse().unwrap();
        let eth10g: IpAddr = "10.0.10.20".parse().unwrap();

        let ranked = rank_ips(&[vpn, wifi, eth1g, eth10g], &local);
        assert_eq!(ranked, vec![eth10g, eth1g, wifi, vpn]);
    }

    #[test]
    fn prefers_direct_pc_to_pc_apipa_ethernet_cable_over_wifi() {
        let local = vec![
            LocalIf { ip: Ipv4Addr::new(192, 168, 1, 10), prefix_len: 24, kind: LinkKind::Wifi, mbps: 866, virtual_adapter: false },
            LocalIf { ip: Ipv4Addr::new(169, 254, 12, 1), prefix_len: 16, kind: LinkKind::Ethernet, mbps: 2500, virtual_adapter: false },
        ];
        let wifi: IpAddr = "192.168.1.50".parse().unwrap();
        let direct_cable: IpAddr = "169.254.12.2".parse().unwrap();

        let ranked = rank_ips(&[wifi, direct_cable], &local);
        assert_eq!(ranked, vec![direct_cable, wifi]);
    }
}
