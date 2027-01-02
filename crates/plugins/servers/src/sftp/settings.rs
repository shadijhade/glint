//! The servers that the person has in their settings for SSH: <https://man.openbsd.org/ssh_config>.

use super::ssh::is_host;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::items_at;
use glint_plugin::letters::is_space;

/// What those settings call them. A pattern for several isn't one of them.
///
/// # Errors
///
/// When nobody waits for it any more.
pub async fn hosts_in_settings() -> Done<Vec<String>> {
    let Some(file) = items_at("%USERPROFILE%/.ssh/config").await?.into_iter().next() else {
        return Ok(Vec::new());
    };
    // They are only suggested. So nothing else waits for them when the file can't be read, or is a link to elsewhere.
    match file.text().await {
        Ok(text) => Ok(hosts_in(&text)),
        Err(Fault::Stopped) => Err(Fault::Stopped),
        Err(_) => Ok(Vec::new()),
    }
}

fn hosts_in(text: &str) -> Vec<String> {
    let mut hosts: Vec<String> = Vec::new();
    for name in text
        .split('\n')
        .filter_map(names_in)
        .flat_map(|names| names.split(is_space))
    {
        if is_host(name) && !hosts.iter().any(|host| host == name) {
            hosts.push(name.to_owned());
        }
    }
    hosts
}

/// What stands behind `Host` in a line: `Host web01 web02`, or `Host = web01`.
fn names_in(line: &str) -> Option<&str> {
    let line = line.trim_start_matches(is_space);
    let (word, rest) = line.split_at_checked(4)?;
    let names = rest.trim_start_matches(is_space);
    let names = match names.strip_prefix('=') {
        Some(names) => names,
        None if names.len() < rest.len() => names,
        None => return None,
    };
    word.eq_ignore_ascii_case("host")
        .then(|| names.split('#').next().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_servers_are_found_however_they_are_written() {
        let text = [
            "# Host commented",
            "Host web01 web02",
            "\tHostName 10.0.0.7",
            "host = nas",
            "HOST=nas2",
            "Host *.example.com !bad gate # the way in",
            "Match host other",
            "HostKeyAlias alias",
            "Host web01",
            "Host",
        ];
        assert_eq!(hosts_in(&text.join("\r\n")), ["web01", "web02", "nas", "nas2", "gate"]);
    }
}
