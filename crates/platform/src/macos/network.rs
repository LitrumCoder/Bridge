//! Darwin routing & ARP table lookup via `sysctl` (`PF_ROUTE`) and `getifaddrs`.

use std::net::Ipv4Addr;

use crate::network::{
    BSD_RT_MSGHDR_LEN, NetworkInfo, parse_bsd_arp, parse_bsd_default_route, parse_bsd_onlink_subnet,
};

const _: () = assert!(std::mem::size_of::<libc::rt_msghdr>() == BSD_RT_MSGHDR_LEN);

fn sysctl_route(op: libc::c_int, flags: libc::c_int) -> Option<Vec<u8>> {
    let mut mib = [libc::CTL_NET, libc::PF_ROUTE, 0, libc::AF_INET, op, flags];
    for _ in 0..3 {
        let mut needed: libc::size_t = 0;
        // SAFETY: `mib` has 6 valid elements; querying required size with null oldp is standard BSD `sysctl`.
        let rc = unsafe {
            libc::sysctl(
                mib.as_mut_ptr(),
                mib.len() as libc::c_uint,
                std::ptr::null_mut(),
                &mut needed,
                std::ptr::null_mut(),
                0,
            )
        };
        if rc != 0 || needed == 0 {
            return None;
        }
        let mut buf = vec![0u8; needed + 1024];
        let mut actual: libc::size_t = buf.len();
        // SAFETY: `buf` is uniquely owned and `actual` is initialized to its byte capacity.
        let rc = unsafe {
            libc::sysctl(
                mib.as_mut_ptr(),
                mib.len() as libc::c_uint,
                buf.as_mut_ptr().cast(),
                &mut actual,
                std::ptr::null_mut(),
                0,
            )
        };
        if rc == 0 {
            buf.truncate(actual);
            return Some(buf);
        }
        let errno = std::io::Error::last_os_error().raw_os_error();
        if errno != Some(libc::ENOMEM) {
            return None;
        }
    }
    None
}

struct IfAddrsGuard(*mut libc::ifaddrs);

impl Drop for IfAddrsGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: pointer returned by `libc::getifaddrs` and freed exactly once.
            unsafe { libc::freeifaddrs(self.0) };
        }
    }
}

fn ifaddrs_subnet(if_index: u16, gateway: Ipv4Addr) -> Option<(Ipv4Addr, u8)> {
    let mut head: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: `head` is valid out-pointer for `getifaddrs`.
    if unsafe { libc::getifaddrs(&mut head) } != 0 || head.is_null() {
        return None;
    }
    let _guard = IfAddrsGuard(head);
    let gw_u32 = u32::from(gateway);
    let mut cur = head;
    while !cur.is_null() {
        // SAFETY: elements in the linked list remain valid until `_guard` drops.
        let ifa = unsafe { &*cur };
        cur = ifa.ifa_next;
        if ifa.ifa_name.is_null() || ifa.ifa_addr.is_null() || ifa.ifa_netmask.is_null() {
            continue;
        }
        // SAFETY: `ifa_name` is NUL-terminated per `getifaddrs` contract.
        let idx = unsafe { libc::if_nametoindex(ifa.ifa_name) };
        if idx != u32::from(if_index) {
            continue;
        }
        // SAFETY: `ifa_addr` and `ifa_netmask` are non-null `sockaddr` pointers.
        let (addr_sa, mask_sa) = unsafe { (&*ifa.ifa_addr, &*ifa.ifa_netmask) };
        if libc::c_int::from(addr_sa.sa_family) != libc::AF_INET
            || (mask_sa.sa_family != 0 && libc::c_int::from(mask_sa.sa_family) != libc::AF_INET)
        {
            continue;
        }
        // SAFETY: `sa_family == AF_INET` implies `sockaddr_in` layout.
        let ip = unsafe {
            let sin: &libc::sockaddr_in = &*ifa.ifa_addr.cast();
            u32::from_be(sin.sin_addr.s_addr)
        };
        // SAFETY: netmask for an `AF_INET` address uses `sockaddr_in`.
        let mask = unsafe {
            let sin: &libc::sockaddr_in = &*ifa.ifa_netmask.cast();
            u32::from_be(sin.sin_addr.s_addr)
        };
        let prefix = mask.leading_ones() as u8;
        if prefix == 0 || prefix == 32 {
            continue;
        }
        if (ip & mask) == (gw_u32 & mask) {
            return Some((Ipv4Addr::from(ip & mask), prefix));
        }
    }
    None
}

pub(crate) fn current_network() -> Option<NetworkInfo> {
    let dump = sysctl_route(libc::NET_RT_DUMP, 0)?;
    let (if_index, gateway) = parse_bsd_default_route(&dump, BSD_RT_MSGHDR_LEN)?;
    let (subnet, prefix_len) = parse_bsd_onlink_subnet(&dump, if_index, gateway, BSD_RT_MSGHDR_LEN)
        .or_else(|| ifaddrs_subnet(if_index, gateway))?;
    let gateway_mac = sysctl_route(libc::NET_RT_FLAGS, libc::RTF_LLINFO)
        .and_then(|arp| parse_bsd_arp(&arp, gateway, BSD_RT_MSGHDR_LEN));
    Some(NetworkInfo {
        gateway,
        gateway_mac,
        subnet,
        prefix_len,
    })
}

pub(crate) fn peer_mac_for_ip(ip: Ipv4Addr) -> Option<[u8; 6]> {
    sysctl_route(libc::NET_RT_FLAGS, libc::RTF_LLINFO)
        .and_then(|arp| parse_bsd_arp(&arp, ip, BSD_RT_MSGHDR_LEN))
}
