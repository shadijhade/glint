//! The devices in the person's own network: which addresses are those of some, and where to look for them.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr};

/// What a network has at most that is looked through whole: as many addresses as one at home has.
const SMALL: u32 = 0xFFFF_FF00;

/// Whether `address` is one that is known only within a network, as those that a router at home gives. No server on the
/// internet has such a one, and this PC has another for itself.
#[must_use]
pub const fn is_nearby(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => address.is_private() || address.is_link_local(),
        IpAddr::V6(address) => address.is_unique_local() || address.is_unicast_link_local(),
    }
}

/// Where other devices can be, for a PC with these `own` addresses, each with the mask of its network. Of a network that
/// is larger than those at home it is the part around the PC.
#[must_use]
pub fn around(own: &[(Ipv4Addr, Ipv4Addr)]) -> Vec<Ipv4Addr> {
    let mut found = BTreeSet::new();
    for &(address, mask) in own {
        if is_nearby(address.into()) {
            let mask = u32::from(mask) | SMALL;
            let first = u32::from(address) & mask;
            // The first one is the network itself, and the last one all in it.
            found.extend((first..first | !mask).skip(1).map(Ipv4Addr::from));
        }
    }
    for (address, _) in own {
        found.remove(address);
    }
    found.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_nearby_has_an_address_that_the_internet_doesnt_know() {
        for address in [
            "192.168.1.7",
            "10.0.0.2",
            "172.16.4.1",
            "169.254.3.4",
            "fe80::1",
            "fd12::5",
        ] {
            assert!(is_nearby(address.parse().unwrap()), "{address}");
        }
        for address in [
            "8.8.8.8",
            "172.32.0.1",
            "127.0.0.1",
            "0.0.0.0",
            "::1",
            "2001:db8::1",
            "::ffff:192.168.1.7",
        ] {
            assert!(!is_nearby(address.parse().unwrap()), "{address}");
        }
    }

    #[test]
    fn devices_are_looked_for_around_the_pc() {
        let around = |own: &[(&str, &str)]| {
            let own: Vec<_> = own
                .iter()
                .map(|(ip, mask)| (ip.parse().unwrap(), mask.parse().unwrap()))
                .collect();
            around(&own).iter().map(Ipv4Addr::to_string).collect::<Vec<_>>()
        };
        let home = around(&[("127.0.0.1", "255.0.0.0"), ("192.168.1.5", "255.255.255.0")]);
        assert_eq!(
            (home.len(), &*home[0], &*home[252]),
            (253, "192.168.1.1", "192.168.1.254")
        );
        assert!(
            !home.contains(&"192.168.1.5".into()),
            "the PC itself isn't another device"
        );
        assert_eq!(
            around(&[("10.0.0.9", "255.255.255.248")]),
            ["10.0.0.10", "10.0.0.11", "10.0.0.12", "10.0.0.13", "10.0.0.14"]
        );
        let large = around(&[("172.20.3.4", "255.240.0.0")]);
        assert_eq!(
            (large.len(), &*large[0], &*large[252]),
            (253, "172.20.3.1", "172.20.3.254")
        );
        // By cable and by radio in one network, a cable to one other PC, and an address of the internet.
        assert_eq!(
            around(&[("192.168.1.5", "255.255.255.0"), ("192.168.1.6", "255.255.255.0")]).len(),
            252
        );
        let none = around(&[("10.8.0.2", "255.255.255.255"), ("93.184.216.34", "255.255.255.0")]);
        assert_eq!(none, Vec::<String>::new());
    }
}
