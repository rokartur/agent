//! This computer's addresses on private networks, and which network each is on: its range and its router. The range
//! alone says little, as most routers give out 192.168.0.0/24 or 192.168.1.0/24. Reading them sends nothing.

use std::net::Ipv4Addr;

use super::address::Lan;

/// One of this computer's addresses that network access may use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Interface {
    /// As the system calls it, such as `en0`.
    pub name: String,
    pub lan: Lan,
    /// The hardware address of the network's router, as `a4:2b:…`. None where there is no router, such as between this
    /// computer and its virtual machines, and while the system does not know it yet.
    pub router: Option<String>,
    /// A program on this computer made the adapter: for virtual machines, containers or a VPN. The owner may allow
    /// its network, but the question does not suggest it.
    pub software: bool,
}

impl Interface {
    /// The network as the owner allows it: `192.168.1.0/24@a4:2b:…`, or the range alone when no router is known.
    pub fn network(&self) -> String {
        match &self.router {
            Some(router) => format!("{}@{router}", self.lan.range()),
            None => self.lan.range(),
        }
    }
}

pub fn interfaces() -> Vec<Interface> {
    usable(system())
}

/// Those of `found` on private IPv4 networks (10/8, 172.16/12, 192.168/16), the hardware's own first. Public
/// addresses, those a system gives itself (169.254/16) and the tailnet's (100.64/10) are left out.
fn usable(mut found: Vec<Interface>) -> Vec<Interface> {
    found.retain(|found| found.lan.ip.is_private() && (8..=30).contains(&found.lan.prefix));
    found.sort_by(|a, b| (a.software, &a.name, a.lan.ip).cmp(&(b.software, &b.name, b.lan.ip)));
    found.dedup_by(|a, b| a.lan == b.lan);
    found
}

/// A hardware address in one spelling. None for what stands for an unknown one.
fn hardware(parts: impl IntoIterator<Item = u8>) -> Option<String> {
    let parts: Vec<u8> = parts.into_iter().collect();
    let known = parts.len() == 6 && parts.iter().any(|part| *part != 0) && parts != [2, 0, 0, 0, 0, 0];
    known.then(|| parts.iter().map(|part| format!("{part:02x}")).collect::<Vec<_>>().join(":"))
}

#[cfg(any(unix, test))]
fn hardware_of(text: &str) -> Option<String> {
    hardware(text.trim().split(':').map(|part| u8::from_str_radix(part, 16)).collect::<Result<Vec<u8>, _>>().ok()?)
}

/// Adapters that programs make, by the names they give them.
fn named_by_software(name: &str) -> bool {
    ["docker", "br-", "veth", "virbr", "vmnet", "vmenet", "vboxnet", "vEthernet", "VirtualBox", "VMware", "feth", "tap", "zt"].iter().any(|start| name.starts_with(start))
        || name.strip_prefix("bridge").is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
}

#[cfg(unix)]
fn system() -> Vec<Interface> {
    let mut list = std::ptr::null_mut();
    // SAFETY: `getifaddrs` fills `list`, which is read here and freed once.
    if unsafe { libc::getifaddrs(&mut list) } != 0 {
        return Vec::new();
    }
    let mut found = Vec::new();
    let mut at = list;
    while !at.is_null() {
        // SAFETY: `at` is an entry of the list, whose pointers are null or valid until `freeifaddrs`. An entry whose
        // address says `AF_INET` holds a `sockaddr_in` in its address and its mask.
        unsafe {
            let entry = &*at;
            at = entry.ifa_next;
            let flags = entry.ifa_flags as libc::c_int;
            // Most VPNs, and the tailnet, are point to point.
            let usable = flags & libc::IFF_UP != 0 && flags & (libc::IFF_LOOPBACK | libc::IFF_POINTOPOINT) == 0;
            if !usable || entry.ifa_addr.is_null() || entry.ifa_netmask.is_null() || i32::from((*entry.ifa_addr).sa_family) != libc::AF_INET {
                continue;
            }
            let read = |address: *const libc::sockaddr| u32::from_be((*address.cast::<libc::sockaddr_in>()).sin_addr.s_addr);
            let name = std::ffi::CStr::from_ptr(entry.ifa_name).to_string_lossy().into_owned();
            let lan = Lan { ip: Ipv4Addr::from_bits(read(entry.ifa_addr)), prefix: read(entry.ifa_netmask).leading_ones() as u8 };
            found.push(Interface { software: software(&name), name, lan, router: None });
        }
    }
    // SAFETY: the list `getifaddrs` gave, freed once and not used again.
    unsafe { libc::freeifaddrs(list) };
    let routers = routers();
    for interface in &mut found {
        interface.router = routers.iter().find(|(name, _)| *name == interface.name).map(|(_, router)| router.clone());
    }
    found
}

#[cfg(target_os = "macos")]
fn software(name: &str) -> bool {
    named_by_software(name)
}

/// Linux links an adapter to the device behind it; one without is a program's.
#[cfg(all(unix, not(target_os = "macos")))]
fn software(name: &str) -> bool {
    named_by_software(name) || !std::path::Path::new("/sys/class/net").join(name).join("device").exists()
}

/// Each interface's router, as macOS resolved it when it joined the network. Its table of hardware addresses is
/// closed to programs; this is where it says which network a service is on.
#[cfg(target_os = "macos")]
fn routers() -> Vec<(String, String)> {
    use system_configuration::core_foundation::base::{CFType, TCFType, ToVoid};
    use system_configuration::core_foundation::{dictionary::CFDictionary, string::CFString};
    use system_configuration::dynamic_store::SCDynamicStoreBuilder;

    let Some(store) = SCDynamicStoreBuilder::new("Agent").build() else { return Vec::new() };
    let Some(keys) = store.get_keys("State:/Network/Service/.*/IPv4") else { return Vec::new() };
    let text = |service: &CFDictionary, key: &str| {
        let value = service.find(CFString::new(key).to_void())?;
        // SAFETY: a value of the dictionary, which outlives this call; its type is checked before it is read.
        unsafe { CFType::wrap_under_get_rule((*value).cast()) }.downcast::<CFString>().map(|text| text.to_string())
    };
    keys.iter()
        .filter_map(|key| {
            let service = store.get(key.clone())?.downcast_into::<CFDictionary>()?;
            Some((text(&service, "InterfaceName")?, hardware_of(&text(&service, "ARPResolvedHardwareAddress")?)?))
        })
        .collect()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn routers() -> Vec<(String, String)> {
    let read = |path| std::fs::read_to_string(path).unwrap_or_default();
    linux_routers(&read("/proc/net/route"), &read("/proc/net/arp"))
}

/// Each interface's router from Linux's tables of routes and of hardware addresses, the preferred route first.
#[cfg(any(all(unix, not(target_os = "macos")), test))]
fn linux_routers(routes: &str, neighbours: &str) -> Vec<(String, String)> {
    let mut found: Vec<(u32, String, Ipv4Addr)> = routes
        .lines()
        .skip(1)
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let [name, to, gateway, _, _, _, metric, mask, ..] = fields[..] else { return None };
            // The table prints an address as the number its bytes make on this processor.
            let gateway = Ipv4Addr::from(u32::from_str_radix(gateway, 16).ok()?.to_ne_bytes());
            (to == "00000000" && mask == "00000000" && !gateway.is_unspecified()).then(|| (metric.parse().unwrap_or(u32::MAX), name.to_string(), gateway))
        })
        .collect();
    found.sort();
    found
        .into_iter()
        .filter_map(|(_, name, gateway)| {
            let known = neighbours.lines().skip(1).find_map(|line| {
                let fields: Vec<&str> = line.split_whitespace().collect();
                let [ip, _, _, address, _, device] = fields[..] else { return None };
                (device == name && ip.parse() == Ok(gateway)).then(|| hardware_of(address)).flatten()
            })?;
            Some((name, known))
        })
        .collect()
}

#[cfg(windows)]
fn system() -> Vec<Interface> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses, GetIfEntry2, IF_TYPE_PPP, IF_TYPE_PROP_VIRTUAL,
        IF_TYPE_SOFTWARE_LOOPBACK, IF_TYPE_TUNNEL, IP_ADAPTER_ADDRESSES_LH, MIB_IF_ROW2,
    };
    use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows_sys::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN, SOCKET_ADDRESS};

    // SAFETY: called with an address of the list below, which holds a `sockaddr_in` when its family says so.
    let ip = |address: &SOCKET_ADDRESS| unsafe {
        let address = address.lpSockaddr;
        (!address.is_null() && (*address).sa_family == AF_INET).then(|| Ipv4Addr::from_bits(u32::from_be((*address.cast::<SOCKADDR_IN>()).sin_addr.S_un.S_addr)))
    };
    let mut size = 16 * 1024u32;
    let mut buffer: Vec<u64> = Vec::new();
    // The list may grow between two calls; 111 (ERROR_BUFFER_OVERFLOW) gives the size it needs now.
    let read = (0..4).any(|_| {
        buffer = vec![0; (size as usize).div_ceil(8)];
        // SAFETY: the buffer holds `size` bytes, aligned for the structures written to it.
        unsafe {
            GetAdaptersAddresses(
                u32::from(AF_INET),
                GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER,
                std::ptr::null(),
                buffer.as_mut_ptr().cast(),
                &mut size,
            ) == 0
        }
    });
    if !read {
        return Vec::new();
    }
    let mut found = Vec::new();
    let mut at: *const IP_ADAPTER_ADDRESSES_LH = buffer.as_ptr().cast();
    while !at.is_null() {
        // SAFETY: an adapter of the list in `buffer`, whose pointers are null or point into it.
        unsafe {
            let adapter = &*at;
            at = adapter.Next;
            // Most VPNs are of one of these types.
            if adapter.OperStatus != IfOperStatusUp || [IF_TYPE_SOFTWARE_LOOPBACK, IF_TYPE_PPP, IF_TYPE_TUNNEL, IF_TYPE_PROP_VIRTUAL].contains(&adapter.IfType) {
                continue;
            }
            let mut length = 0;
            while !adapter.FriendlyName.is_null() && *adapter.FriendlyName.add(length) != 0 {
                length += 1;
            }
            let name = if length == 0 { "network".into() } else { String::from_utf16_lossy(std::slice::from_raw_parts(adapter.FriendlyName, length)) };
            let mut row = MIB_IF_ROW2 { InterfaceLuid: adapter.Luid, ..Default::default() };
            // The first flag says hardware is behind the adapter. One that cannot be asked is not suggested.
            let real = GetIfEntry2(&mut row) == 0 && row.InterfaceAndOperStatusFlags._bitfield & 1 != 0;
            let mut router = None;
            let mut gateway = adapter.FirstGatewayAddress;
            while !gateway.is_null() && router.is_none() {
                router = ip(&(*gateway).Address).and_then(|gateway| neighbour(adapter.Luid, gateway));
                gateway = (*gateway).Next;
            }
            let mut address = adapter.FirstUnicastAddress;
            while !address.is_null() {
                if let Some(ip) = ip(&(*address).Address) {
                    let lan = Lan { ip, prefix: (*address).OnLinkPrefixLength };
                    found.push(Interface { software: !real || named_by_software(&name), name: name.clone(), lan, router: router.clone() });
                }
                address = (*address).Next;
            }
        }
    }
    found
}

/// The hardware address Windows has for `ip` on an adapter. Nothing is asked of the network.
#[cfg(windows)]
fn neighbour(adapter: windows_sys::Win32::NetworkManagement::Ndis::NET_LUID_LH, ip: Ipv4Addr) -> Option<String> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{GetIpNetEntry2, MIB_IPNET_ROW2};
    use windows_sys::Win32::Networking::WinSock::{AF_INET, NlnsProbe};

    let mut row = MIB_IPNET_ROW2 { InterfaceLuid: adapter, ..Default::default() };
    // SAFETY: the row says which entry is asked for and takes the answer; the address in it is an IPv4 one.
    unsafe {
        row.Address.Ipv4.sin_family = AF_INET;
        row.Address.Ipv4.sin_addr.S_un.S_addr = u32::from(ip).to_be();
        if GetIpNetEntry2(&mut row) != 0 {
            return None;
        }
    }
    (row.State >= NlnsProbe).then(|| hardware(row.PhysicalAddress.iter().take(row.PhysicalAddressLength as usize).copied())).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(name: &str, ip: [u8; 4], prefix: u8, software: bool) -> Interface {
        Interface { name: name.into(), lan: Lan { ip: ip.into(), prefix }, router: None, software }
    }

    #[test]
    fn only_private_addresses_are_used() {
        let private = [found("en0", [192, 168, 1, 20], 24, false), found("en1", [10, 0, 0, 7], 8, false), found("en2", [172, 16, 5, 1], 12, false)];
        for left_out in [
            found("eth0", [203, 0, 113, 7], 24, false),
            found("eth0", [172, 32, 0, 1], 16, false),
            found("eth0", [169, 254, 10, 1], 16, false),
            found("Tailscale", [100, 64, 0, 9], 10, false),
            found("lo0", [127, 0, 0, 1], 8, false),
            found("eth0", [0, 0, 0, 0], 24, false),
            // One host, and a range no network has.
            found("eth0", [10, 0, 0, 7], 32, false),
            found("eth0", [10, 0, 0, 7], 0, false),
        ] {
            assert_eq!(usable(vec![left_out.clone()]), [], "{left_out:?}");
            assert_eq!(usable([&private[..], std::slice::from_ref(&left_out)].concat()), private, "{left_out:?}");
        }
    }

    #[test]
    fn the_hardware_comes_first_and_an_address_once() {
        let made = found("bridge100", [192, 168, 64, 1], 24, true);
        let real = found("en0", [192, 168, 1, 20], 24, false);
        assert_eq!(usable(vec![made.clone(), real.clone(), found("en7", [192, 168, 1, 20], 24, false)]), [real, made]);
        for (name, software) in [
            ("en0", false),
            ("eth0", false),
            ("wlan0", false),
            ("Wi-Fi", false),
            ("bridge", false),
            ("bridge100", true),
            ("docker0", true),
            ("br-3f1c", true),
            ("feth1234", true),
            ("tap0", true),
            ("ztabcdef", true),
            ("vEthernet (WSL)", true),
        ] {
            assert_eq!(named_by_software(name), software, "{name}");
        }
    }

    #[test]
    fn a_network_is_its_range_and_its_router() {
        let mut home = found("en0", [192, 168, 1, 20], 24, false);
        assert_eq!(home.network(), "192.168.1.0/24");
        home.router = hardware_of("A4:2b:0:1:2:3");
        assert_eq!(home.network(), "192.168.1.0/24@a4:2b:00:01:02:03");
        for unknown in ["", "00:00:00:00:00:00", "02:00:00:00:00:00", "a4:2b:00:01:02", "a4:2b:00:01:02:zz"] {
            assert_eq!(hardware_of(unknown), None, "{unknown}");
        }
    }

    #[test]
    fn linux_says_the_router_of_each_interface() {
        // The bytes of 192.168.1.1 and 10.0.0.1 as this processor's number, as the table prints them.
        let hex = |ip: [u8; 4]| format!("{:08X}", u32::from_ne_bytes(ip));
        let (home, office) = (hex([192, 168, 1, 1]), hex([10, 0, 0, 1]));
        let routes = format!(
            "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n\
             tun0\t00000000\t00000000\t0001\t0\t0\t50\t00000000\t0\t0\t0\n\
             wlan0\t00000000\t{home}\t0003\t0\t0\t600\t00000000\t0\t0\t0\n\
             eth0\t00000000\t{office}\t0003\t0\t0\t100\t00000000\t0\t0\t0\n\
             eth0\t0000000A\t00000000\t0001\t0\t0\t100\t00FFFFFF\t0\t0\t0\n"
        );
        let arp = "IP address       HW type     Flags       HW address            Mask     Device\n\
                   192.168.1.1      0x1         0x2         a4:2b:00:01:02:03     *        wlan0\n\
                   192.168.1.1      0x1         0x2         66:66:66:66:66:66     *        eth0\n\
                   10.0.0.1         0x1         0x0         00:00:00:00:00:00     *        eth0\n";
        assert_eq!(linux_routers(&routes, arp), [("wlan0".to_string(), "a4:2b:00:01:02:03".to_string())]);
        assert_eq!(linux_routers("", ""), []);
    }

    #[test]
    fn this_computers_addresses_are_private_and_outside_a_tunnel() {
        let all = interfaces();
        for found in &all {
            assert!(found.lan.ip.is_private() && found.lan.prefix >= 8, "{found:?}");
            assert!(!["utun", "tun", "ppp", "lo", "tailscale"].iter().any(|name| found.name.starts_with(name)), "{found:?}");
        }
        eprintln!("network access: {} private addresses, {} with a known router", all.len(), all.iter().filter(|found| found.router.is_some()).count());
    }
}
