//! The devices in the person's own network, for a plugin that may exchange data with them: phones, televisions, printers,
//! and a PC or a disk in the next room. Nobody knows which there are, so each address there can be is asked.

use glint_model::plugins::nearby::{around, is_nearby};
use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::task::JoinSet;
use tokio::time::timeout;
use url::{Host, Url};

/// How long a device may take to answer. A phone whose screen is off often hears only the second time that it is asked
/// for, which is a second after the first.
const PATIENCE: Duration = Duration::from_secs(2);

/// Whether `url` is an address of a device in the person's network. A name is none: a server on the internet could give
/// itself one that leads to such a device.
pub(super) fn is_at(url: &Url) -> bool {
    let address = match url.host() {
        Some(Host::Ipv4(address)) => IpAddr::V4(address),
        Some(Host::Ipv6(address)) => IpAddr::V6(address),
        Some(Host::Domain(_)) | None => return false,
    };
    is_nearby(address) || stand_in().is_some_and(|stand_in| address == stand_in)
}

/// The addresses of the devices that answer at `port`, in their order.
pub(super) async fn devices(port: u16) -> Vec<Ipv4Addr> {
    let own = glint_win::network::own_addresses().unwrap_or_default();
    answering(around(&own).into_iter().chain(stand_in()), port).await
}

/// Those of `addresses` that answer at `port`, in their order. They are all asked at once.
async fn answering(addresses: impl Iterator<Item = Ipv4Addr>, port: u16) -> Vec<Ipv4Addr> {
    let mut asked = JoinSet::new();
    for address in addresses {
        asked.spawn(async move {
            let answer = timeout(PATIENCE, TcpStream::connect((address, port))).await;
            matches!(answer, Ok(Ok(_))).then_some(address)
        });
    }
    let mut found: Vec<Ipv4Addr> = asked.join_all().await.into_iter().flatten().collect();
    found.sort_unstable();
    found
}

/// Another address that counts as one of a device nearby, for who works on a plugin or on Glint: in a debug build it is
/// what `GLINT_PLUGIN_NEARBY` says, so a server on this PC can stand for a phone.
fn stand_in() -> Option<Ipv4Addr> {
    if cfg!(test) {
        return Some(Ipv4Addr::LOCALHOST);
    }
    let said = cfg!(debug_assertions).then(|| std::env::var("GLINT_PLUGIN_NEARBY").ok());
    said.flatten()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::async_runtime::block_on;
    use std::net::TcpListener;

    #[test]
    fn only_addresses_in_a_network_are_those_of_devices_nearby() {
        let is_at = |url: &str| is_at(&Url::parse(url).unwrap());
        for device in [
            "http://192.168.1.7:53317/a",
            "https://10.0.0.2",
            "http://[fe80::1]:8080",
            "http://127.0.0.1",
        ] {
            assert!(is_at(device), "{device}");
        }
        // The last one leads to a device, but only who keeps that name on the internet says so.
        for other in [
            "https://93.184.216.34",
            "http://[::1]",
            "http://nas",
            "http://192.168.1.7.nip.io",
        ] {
            assert!(!is_at(other), "{other}");
        }
    }

    #[test]
    fn a_device_that_answers_at_the_port_is_found() {
        let device = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = device.local_addr().unwrap().port();
        let near = [Ipv4Addr::new(127, 0, 0, 9), Ipv4Addr::LOCALHOST];
        assert_eq!(block_on(answering(near.into_iter(), port)), [Ipv4Addr::LOCALHOST]);
        drop(device);
        assert_eq!(block_on(answering(near.into_iter(), port)), Vec::<Ipv4Addr>::new());
    }
}
