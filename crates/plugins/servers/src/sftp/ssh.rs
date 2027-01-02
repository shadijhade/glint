//! Reaches a server through Windows' own `ssh`, which has the keys of the person, their agent and their settings.

use super::host_keys::{agree_to, agreed_key_of};
use super::session::{Heard, Session};
use crate::reasons::{Came, UnknownKey, Wrong};
use crate::server::Sftp;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::letters::{is_word, trimmed};
use glint_plugin::programs::{Running, Words, program};
use glint_plugin::{js, say};
use std::rc::Rc;

const OPTIONS: [&str; 11] = [
    // Nobody would see what it asks. So it fails instead, and says why.
    "BatchMode=yes",
    "LogLevel=ERROR",
    "ConnectTimeout=15",
    // After three times without an answer the server is gone.
    "ServerAliveInterval=10",
    "StrictHostKeyChecking=yes",
    "UpdateHostKeys=no",
    // What the person's settings may have for work in a terminal.
    "ClearAllForwardings=yes",
    "ForwardAgent=no",
    "PermitLocalCommand=no",
    "RemoteCommand=none",
    "RequestTTY=no",
];

/// What an `ssh` says that can't be told which key is the right one: one from before 2021, or that of Git.
fn cannot_know(errors: &str) -> bool {
    errors.to_ascii_lowercase().contains("knownhostscommand")
}

/// Whether `ssh` can be told to go there. What begins with a `-` it would take for an option.
#[must_use]
pub fn is_host(host: &str) -> bool {
    let is_first = |letter: char| letter.is_ascii_alphanumeric() || matches!(letter, '_' | '[' | ':');
    let is_other = |letter: char| is_word(letter) || matches!(letter, '.' | ':' | '[' | ']' | '-');
    host.starts_with(is_first) && host.chars().all(is_other)
}

/// What a server says through `ssh`.
struct Spoken {
    server: Sftp,
    running: Running,
    is_heard: bool,
}

impl Heard for Spoken {
    async fn next(&mut self) -> Came<Option<Vec<u8>>> {
        match self.running.part().await {
            Ok(part) => {
                self.is_heard |= part.is_some();
                Ok(part)
            }
            // Whatever `ssh` says after that means only that the server has hung up.
            Err(Fault::Exited(_)) if self.is_heard => Ok(None),
            Err(Fault::Exited(exited)) => Err(failure_of(&exited.errors, &self.server).await?),
            Err(fault) => Err(fault.into()),
        }
    }
}

/// Signs in to a server, and has it speak SFTP.
///
/// # Errors
///
/// Why it can't, and [`Wrong::UnknownKey`] when the person has to agree to its key first.
pub async fn session_to(server: &Sftp) -> Came<Rc<Session>> {
    let args = arguments_for(server, agreed_key_of(server).await?.as_deref());
    let words = Words::new();
    let heard = Spoken {
        server: server.clone(),
        running: program("ssh", args).hears(&words).start().await?,
        is_heard: false,
    };
    Session::with(words, heard).await
}

/// What went wrong when `ssh` has ended before the server said anything, from the `errors` that it wrote.
///
/// # Errors
///
/// When that can't be found out.
pub async fn failure_of(errors: &str, server: &Sftp) -> Came<Wrong> {
    if cannot_know(errors) {
        // From now on, its own list of servers counts.
        agree_to(server, None).await?;
    } else if errors.contains("Host key verification failed") {
        let known = agreed_key_of(server).await?;
        let is_changed = known.is_some() || errors.contains("IDENTIFICATION HAS CHANGED");
        let key = key_shown_to(arguments_for(server, known.as_deref())).await?;
        return Ok(Wrong::UnknownKey(UnknownKey { key, is_changed }));
    }
    Ok(Wrong::said(reason_in(errors, server)))
}

/// What `ssh` is started with for a server, whose key is `known` when the person has agreed to one.
#[must_use]
pub fn arguments_for(server: &Sftp, known: Option<&str>) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    let mut with = |some: &[&str]| args.extend(some.iter().map(|arg| (*arg).to_owned()));
    for option in OPTIONS {
        with(&["-o", option]);
    }
    if let Some(known) = known {
        with(&["-o", &knows(known)]);
    }
    if let Some(port) = server.port {
        with(&["-p", &js::text(port)]);
    }
    if !server.user.is_empty() {
        with(&["-l", &server.user]);
    }
    if !server.key_file.is_empty() {
        with(&["-i", &server.key_file]);
    }
    with(&["-s", "--", &server.host, "sftp"]);
    args
}

/// Has `ssh` know a server by its `key`. It takes known keys from files, or from a program that writes them. So Windows' own
/// shell says that the key which the server shows is known, if that is the one.
fn knows(key: &str) -> String {
    format!("KnownHostsCommand=C:\\Windows\\System32\\cmd.exe /c if %f=={key} echo %H %t %K")
}

/// What `ssh` says when something is wrong, and what that means. The first one that fits counts.
fn meaning_of(said: &str, server: &Sftp) -> Option<String> {
    let has = |all: &[&str]| all.iter().any(|words| said.contains(words));
    let Sftp {
        host, port, key_file, ..
    } = server;
    Some(if has_no_key(said) {
        say!("There is no key at {path}", path = key_file)
    } else if has(&["UNPROTECTED PRIVATE KEY FILE"]) {
        say!("Others can read your key file, so ssh doesn't use it. Let nobody read it but yourself")
    } else if has(&["Permission denied (", "Too many authentication failures"]) {
        say!(
            "The server takes none of your keys. The public one has to stand in ~/.ssh/authorized_keys there. If yours has a passphrase, add it to ssh-agent first"
        )
    } else if has(&["Could not resolve hostname"]) {
        say!("There is no server called “{host}”", host = host)
    } else if said.is_empty() || has(&["Connection refused"]) {
        // Windows' own says nothing when the server refuses the connection.
        say!("The server takes no SSH there. Is the port right?")
    } else if has(&["timed out", "not responding"]) {
        say!("The server doesn't answer")
    } else if has(&["subsystem request failed"]) {
        say!("The server has no SFTP")
    } else if cannot_know(said) {
        let command = match port {
            Some(port) => format!("ssh -p {} {host}", js::text(*port)),
            None => format!("ssh {host}"),
        };
        say!(
            "This ssh can't be told the key of a server. Run “{command}” in a terminal once and say yes to the key, then try again here",
            command = command
        )
    } else {
        return None;
    })
}

/// Whether the file is missing that the person has named for their key.
fn has_no_key(said: &str) -> bool {
    said.split(['\r', '\n']).any(|line| {
        let file = line.split_once("Identity file ");
        file.is_some_and(|(_, rest)| rest.contains(" not accessible"))
    })
}

fn reason_in(errors: &str, server: &Sftp) -> String {
    let said = trimmed(errors);
    if let Some(meaning) = meaning_of(said, server) {
        return meaning;
    }
    let lines: Vec<&str> = said
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect();
    // Of mistakes in the person's settings, the last line says only how many there are.
    let mistake = lines.iter().find(|line| line.contains("Bad configuration option"));
    let words = mistake.or_else(|| lines.last()).copied().unwrap_or_default();
    say!("ssh can't connect: {words}", words = words)
}

/// The key that a server shows, as `ssh` tells it on its way to the same failure.
async fn key_shown_to(args: Vec<String>) -> Done<String> {
    let args = std::iter::once("-v".to_owned()).chain(args);
    let ran = program("ssh", args).codes(&[255]).run().await?;
    last_key_in(&ran.errors).ok_or_else(|| Fault::said(say!("The server doesn't show its key")))
}

/// The last key that `ssh` has told of: behind another server, that is the one of the server itself.
fn last_key_in(errors: &str) -> Option<String> {
    let is_digit = |letter: char| is_word(letter) || matches!(letter, '+' | '/');
    errors.rmatch_indices("Server host key: ").find_map(|(at, words)| {
        let (kind, rest) = errors.get(at + words.len()..)?.split_once(' ')?;
        let digits = rest.strip_prefix("SHA256:")?;
        let digits = digits
            .split_at(digits.find(|letter| !is_digit(letter)).unwrap_or(digits.len()))
            .0;
        let is_one = !kind.is_empty() && !kind.contains(char::is_whitespace) && !digits.is_empty();
        is_one.then(|| format!("SHA256:{digits}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "SHA256:+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU";

    fn server() -> Sftp {
        Sftp {
            host: "example.com".into(),
            ..Sftp::default()
        }
    }

    #[test]
    fn ssh_gets_what_the_person_has_filled_in_and_its_own_settings_count_for_all_else() {
        let behind = |server: &Sftp, known| {
            let args = arguments_for(server, known);
            let last = args.iter().rposition(|arg| arg == "-o").expect("it has options");
            args.get(last + 2..).expect("there is more").join(" ")
        };
        assert_eq!(behind(&server(), None), "-s -- example.com sftp");
        let whole = Sftp {
            port: Some(2222.0),
            user: "me".into(),
            key_file: "C:\\my keys\\id".into(),
            ..server()
        };
        assert_eq!(
            behind(&whole, None),
            "-p 2222 -l me -i C:\\my keys\\id -s -- example.com sftp"
        );
        let known = arguments_for(&server(), Some(KEY));
        let command = format!("KnownHostsCommand=C:\\Windows\\System32\\cmd.exe /c if %f=={KEY} echo %H %t %K");
        assert!(known.contains(&command), "{known:?}");
        assert!(
            !arguments_for(&server(), None)
                .iter()
                .any(|arg| arg.starts_with("KnownHosts"))
        );
    }

    #[test]
    fn what_ssh_would_take_for_an_option_is_no_server() {
        for host in ["example.com", "web_01", "10.0.0.7", "[fe80::1]", "fe80::1", "nas", "_a"] {
            assert!(is_host(host), "{host}");
        }
        for host in [
            "-oProxyCommand=calc",
            "",
            "a b",
            "*.example.com",
            "a;b",
            "a%b",
            "a\nb",
            ".a",
            "ü",
        ] {
            assert!(!is_host(host), "{host}");
        }
    }

    #[test]
    fn what_ssh_says_is_said_in_plain_words() {
        let server = Sftp {
            port: Some(2222.0),
            key_file: "C:\\gone".into(),
            ..server()
        };
        for (errors, reason) in [
            (
                "Warning: Identity file C:\\gone not accessible: No such file.",
                "There is no key at C:\\gone",
            ),
            (
                "@ WARNING: UNPROTECTED PRIVATE KEY FILE! @",
                "Others can read your key file",
            ),
            (
                "me@example.com: Permission denied (publickey).",
                "The server takes none of your keys",
            ),
            (
                "Received disconnect: Too many authentication failures",
                "The server takes none of your keys",
            ),
            (
                "ssh: Could not resolve hostname example.com: No such host",
                "There is no server called “example.com”",
            ),
            (" \r\n", "The server takes no SSH there. Is the port right?"),
            (
                "ssh: connect to host: Connection refused",
                "The server takes no SSH there.",
            ),
            (
                "ssh: connect to host: Connection timed out",
                "The server doesn't answer",
            ),
            ("subsystem request failed on channel 0", "The server has no SFTP"),
            (
                "line 0: Bad configuration option: knownhostscommand",
                "This ssh can't be told the key of a server. Run “ssh -p 2222 example.com” in",
            ),
            (
                "First line\r\nbanner exchange: invalid format\r\n",
                "ssh can't connect: banner exchange: invalid format",
            ),
            (
                "x: Bad configuration option: y\r\nx: terminating, 1 bad options",
                "ssh can't connect: x: Bad configuration option: y",
            ),
        ] {
            let said = reason_in(errors, &server);
            assert!(said.starts_with(reason), "{errors}: {said}");
        }
    }

    #[test]
    fn behind_another_server_the_key_that_counts_is_that_of_the_last_one() {
        let other = "debug1: Server host key: ssh-ed25519 SHA256:abc\r\ndebug1: read_passphrase\r\n";
        assert_eq!(
            last_key_in(&format!("{other}debug1: Server host key: ssh-rsa {KEY}\r\n")).as_deref(),
            Some(KEY)
        );
        assert_eq!(last_key_in(other).as_deref(), Some("SHA256:abc"));
        assert_eq!(last_key_in("debug1: Server host key: ssh-rsa MD5:12"), None);
    }
}
