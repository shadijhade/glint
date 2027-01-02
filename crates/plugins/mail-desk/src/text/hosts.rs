//! The servers that addresses belong to, and whether two of them are in the same hands.

use glint_plugin::url::Url;

/// The server that a link leads to, be it one to a page or to somebody's mail, in small letters.
#[must_use]
pub fn host_of(address: &str) -> String {
    let begins = |with: &str| {
        address
            .get(..with.len())
            .is_some_and(|begin| begin.eq_ignore_ascii_case(with))
    };
    if begins("http:") || begins("https:") {
        return Url::parse(address).map(|url| url.host).unwrap_or_default();
    }
    let plain = if begins("mailto:") {
        let who = address.get("mailto:".len()..).unwrap_or_default();
        who.split('?').next().unwrap_or_default()
    } else {
        address
    };
    mail_host_of(&plain.replace("%40", "@"))
}

/// The server in the address of somebody's mail, in small letters. Anything can stand before its last "@".
#[must_use]
pub fn mail_host_of(address: &str) -> String {
    address
        .rsplit_once('@')
        .map_or(address, |(_, host)| host)
        .to_lowercase()
}

/// Whether both belong to one owner, as "mail.example.co.uk" and "example.co.uk" do.
#[must_use]
pub fn have_same_owner(host: &str, other: &str) -> bool {
    home_of(host) == home_of(other)
}

/// In some countries, what somebody owns stands below one of these: "example.co.uk".
const BELOW_COUNTRY: [&str; 12] = [
    "ac", "co", "com", "edu", "go", "gob", "gov", "gv", "ne", "net", "or", "org",
];

/// What the owner has of the name of a server.
fn home_of(host: &str) -> &str {
    let mut parts = host.rsplit('.');
    // Within a company there are servers with a single name.
    let (last, before) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    // A number says nothing of who else has a similar one.
    if last.bytes().all(|digit| digit.is_ascii_digit()) {
        return host;
    }
    let is_below = last.encode_utf16().count() == 2 && BELOW_COUNTRY.contains(&before);
    let begin = host.rmatch_indices('.').nth(if is_below { 2 } else { 1 });
    begin.map_or(host, |(at, _)| host.get(at + 1..).unwrap_or(host))
}
