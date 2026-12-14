//! Disk images and installers, through 7-Zip (a tool Glint installs; 7z.exe with the 7z.dll that reads
//! every format it knows): ISO and IMG discs, VHD, VHDX, VMDK, QCOW2 and VDI disks, DMG, WIM and ESD,
//! ext, APFS, HFS and squashfs file systems, NSIS installers and programs' resources, Debian and RPM
//! packages, CPIO and CHM. Its technical listing (`7z l -slt`) gives the entries; one entry streams out of
//! `7z e -so`, several are extracted together (`7z x` with a list) into a folder of the run's own and read
//! from there. 7-Zip runs without a console window, ended with Glint.

use super::read::ItemIndex;
use super::tree::{ENCRYPTED, Item};
use super::{Damage, Failure, Unreadable};
use glint_win::job_objects::Job;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};

/// Extensions 7-Zip opens that Enter browses (Windows can't mount these).
pub(super) const BROWSED: &[&str] = &[
    "dmg", "wim", "esd", "swm", "vmdk", "qcow2", "qcow", "vdi", "squashfs", "sfs", "deb", "rpm", "cpio", "chm", "xar",
    "apfs", "hfs", "hfsx", "ext2", "ext3", "ext4", "lzh", "lha", "arj", "cramfs",
];
/// Extensions 7-Zip opens that Enter does something else with (Windows mounts discs and disks, runs
/// programs): "Open as archive" looks inside.
pub(super) const ON_REQUEST: &[&str] = &["iso", "img", "vhd", "vhdx", "exe"];

pub(super) struct ImageSource {
    path: PathBuf,
    /// Each entry's path as 7-Zip lists it (what extracting it asks for).
    names: Vec<String>,
}

/// The command that runs 7-Zip.
///
/// # Errors
///
/// When 7-Zip isn't installed.
fn seven_zip() -> Result<Command, Failure> {
    crate::tools::command("7zip").map_err(|_| Failure::NoSevenZip)
}

/// 7-Zip's local date, "2024-01-02 03:04:05[.fraction]", as Unix ms (taken as UTC: close enough for a listing).
fn parse_time(text: &str) -> i64 {
    let t = text.trim();
    if t.len() < 19 {
        return 0;
    }
    let num = |from: usize, to: usize| t.get(from..to).and_then(|s| s.parse::<i64>().ok());
    let (Some(year), Some(month), Some(day), Some(hour), Some(minute), Some(second)) =
        (num(0, 4), num(5, 7), num(8, 10), num(11, 13), num(14, 16), num(17, 19))
    else {
        return 0;
    };
    let days = glint_model::calendar::days_from_civil(year, month, day);
    ((days * 86_400) + hour * 3600 + minute * 60 + second) * 1000
}

/// 7-Zip's technical listing: the entries, and each one's name as 7-Zip calls it.
///
/// # Errors
///
/// When the listing has more than `max_entries` entries.
fn parse_listing(text: &str, max_entries: usize) -> Result<(Vec<Item>, Vec<String>), Failure> {
    let mut items = Vec::new();
    let mut names = Vec::new();
    for block in text.split("\n\n").map(str::trim).filter(|b| !b.is_empty()) {
        let mut item = Item::default();
        let mut name = None;
        for line in block.lines() {
            let Some((key, value)) = line
                .split_once(" = ")
                .or_else(|| line.strip_suffix(" =").map(|k| (k, "")))
            else {
                continue;
            };
            match key.trim() {
                "Path" => name = Some(value.to_string()),
                "Folder" => item.dir = value.trim() == "+",
                "Size" => item.size = value.trim().parse().unwrap_or(0),
                "Modified" => item.modified = parse_time(value),
                "Encrypted" if value.trim() == "+" => item.attrs |= ENCRYPTED,
                "Attributes" => {
                    // "D" for a folder in 7-Zip's Windows-style attributes ("DA", "RHS").
                    let flags = value.split_whitespace().next().unwrap_or_default();
                    if !flags.starts_with('-') && flags.contains('D') {
                        item.dir = true;
                    }
                    if !flags.starts_with('-') {
                        item.attrs |= u32::from(flags.contains('R'))
                            | (u32::from(flags.contains('H')) << 1)
                            | (u32::from(flags.contains('S')) << 2);
                    }
                }
                _ => {}
            }
        }
        // The block about the archive itself has a Type; entries don't.
        if block.lines().any(|l| l.starts_with("Type = ")) && !block.lines().any(|l| l.starts_with("Folder = ")) {
            continue;
        }
        let Some(name) = name.filter(|n| !n.is_empty()) else {
            continue;
        };
        item.path = name.replace('\\', "/");
        items.push(item);
        names.push(name);
        if items.len() > max_entries {
            return Err(Failure::TooManyEntries(max_entries));
        }
    }
    Ok((items, names))
}

/// Lists the archive at `path` with 7-Zip (its technical listing, read from its output).
///
/// # Errors
///
/// When 7-Zip isn't installed or can't be run, or can't open the file as an archive.
pub(super) fn open(path: &Path, max_entries: usize) -> Result<(ImageSource, Vec<Item>), Failure> {
    let mut command = seven_zip()?;
    command
        .args(["l", "-slt", "-ba", "-sccUTF-8", "-p-", "--"])
        .arg(path)
        .stdin(Stdio::null());
    let done = command.output().map_err(|e| Failure::Io(e.into()))?;
    let text = String::from_utf8_lossy(&done.stdout).replace("\r\n", "\n");
    if !done.status.success() && text.trim().is_empty() {
        let said = String::from_utf8_lossy(&done.stderr);
        let why = said
            .lines()
            .map(str::trim)
            .rfind(|l| !l.is_empty() && !l.starts_with("7-Zip"));
        return Err(match why {
            Some(why)
                if why.contains("Can not open the file as archive")
                    || why.contains("Cannot open the file as archive") =>
            {
                Failure::Unreadable(Unreadable::SevenZipCantOpen)
            }
            Some(why) => Failure::Damaged(Damage::SevenZipSays(why.to_string())),
            None => Failure::Damaged(Damage::SevenZipCantOpen),
        });
    }
    let (items, names) = parse_listing(&text, max_entries)?;
    Ok((
        ImageSource {
            path: path.to_path_buf(),
            names,
        },
        items,
    ))
}

/// Holds `child` in a job that Windows ends when Glint does, so that it can't outlive Glint. A
/// child Windows won't move (one already gone) just stays out; one still running that can't be
/// held is ended here and that is the error.
///
/// # Errors
///
/// When Windows can't make the job, or can't hold a child that is still running.
fn hold(child: &mut Child) -> Result<Option<Job>, Failure> {
    let job = match Job::ending() {
        Ok(job) => job,
        Err(e) => {
            return ended(
                child,
                Failure::Io(io::Error::other(windows::core::Error::from(e)).into()),
            );
        }
    };
    match job.assign(&*child) {
        Ok(()) => Ok(Some(job)),
        // A process Windows won't move (one already gone) just stays out.
        Err(_) if matches!(child.try_wait(), Ok(Some(_))) => Ok(None),
        Err(e) => ended(
            child,
            Failure::Io(io::Error::other(windows::core::Error::from(e)).into()),
        ),
    }
}

/// `child` ended, or `error` if it is still running.
///
/// # Errors
///
/// `error`, when the child is still running; it is ended first.
fn ended(child: &mut Child, error: Failure) -> Result<Option<Job>, Failure> {
    if matches!(child.try_wait(), Ok(Some(_))) {
        return Ok(None);
    }
    // Either way, the error says the child couldn't be held.
    let _ = child.kill();
    let _ = child.wait();
    Err(error)
}

/// The outcome of one 7-Zip run, kept so that a failure isn't read as success.
///
/// # Errors
///
/// When 7-Zip ended with a failure status.
fn finished(status: ExitStatus) -> Result<(), Failure> {
    if status.success() {
        Ok(())
    } else {
        Err(Failure::Unreadable(Unreadable::SevenZipCantExtract))
    }
}

impl ImageSource {
    pub(super) fn problem(&self, item: ItemIndex) -> Option<Failure> {
        (item >= self.names.len()).then_some(Failure::NotFound)
    }

    /// One entry streams out of 7-Zip; several are extracted together into a folder of their own, then read.
    pub(super) fn read_each(
        &self,
        items: &[ItemIndex],
        each: &mut dyn FnMut(ItemIndex, &mut dyn Read) -> bool,
        skipped: &mut dyn FnMut(u64) -> bool,
    ) -> Vec<(ItemIndex, Failure)> {
        let _ = skipped;
        let mut failed = Vec::new();
        let mut wanted: Vec<(ItemIndex, &str)> = Vec::with_capacity(items.len());
        for &item in items {
            match self.names.get(item) {
                Some(name) => wanted.push((item, name)),
                None => failed.push((item, Failure::NotFound)),
            }
        }
        if wanted.len() <= 4 {
            for (item, name) in wanted {
                match self.stream(item, name, each) {
                    Ok(true) => {}
                    Ok(false) => failed.push((item, Failure::Cancelled)),
                    Err(e) => failed.push((item, e)),
                }
            }
            return failed;
        }
        let out = std::env::temp_dir()
            .join("Glint")
            .join(format!("7z-{}-{}", std::process::id(), unique()));
        let list = out.with_extension("txt");
        let result = (|| -> Result<(), Failure> {
            std::fs::create_dir_all(&out).map_err(|e| Failure::Io(e.into()))?;
            let names: Vec<&str> = wanted.iter().map(|&(_, name)| name).collect();
            std::fs::write(&list, names.join("\n")).map_err(|e| Failure::Io(e.into()))?;
            let mut command = seven_zip()?;
            command
                .args(["x", "-y", "-spd", "-scsUTF-8", "-sccUTF-8", "-p-"])
                .arg(format!("-o{}", out.display()))
                .arg(format!("-i@{}", list.display()))
                .arg("--")
                .arg(&self.path);
            command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            finished(command.status().map_err(|e| Failure::Io(e.into()))?)?;
            Ok(())
        })();
        if let Err(e) = result {
            failed.extend(wanted.iter().map(|&(i, _)| (i, e.clone())));
        } else {
            for (n, &(item, name)) in wanted.iter().enumerate() {
                let relative = name.replace('/', "\\");
                let file = out.join(&relative);
                // Kept inside the folder it was extracted to, whatever the name says.
                if relative.split('\\').any(|part| part == "..") || !file.starts_with(&out) {
                    failed.push((item, Failure::Unreadable(Unreadable::LeadsOutside)));
                    continue;
                }
                match std::fs::File::open(&file) {
                    Ok(mut f) => {
                        if !each(item, &mut f) {
                            failed.extend(wanted.iter().skip(n).map(|&(i, _)| (i, Failure::Cancelled)));
                            break;
                        }
                    }
                    Err(_) => failed.push((item, Failure::Unreadable(Unreadable::SevenZipCantExtract))),
                }
            }
        }
        crate::fsx::tidy(std::fs::remove_dir_all(&out));
        crate::fsx::tidy(std::fs::remove_file(&list));
        failed
    }

    /// `item`, which 7-Zip's listing names `name`, straight out of 7-Zip's standard output.
    ///
    /// # Errors
    ///
    /// When 7-Zip isn't installed or can't be run, or fails on the item.
    fn stream(
        &self,
        item: ItemIndex,
        name: &str,
        each: &mut dyn FnMut(ItemIndex, &mut dyn Read) -> bool,
    ) -> Result<bool, Failure> {
        let mut command = seven_zip()?;
        command
            .args(["e", "-so", "-spd", "-sccUTF-8", "-p-", "--"])
            .arg(&self.path)
            .arg(name);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = command.spawn().map_err(|e| Failure::Io(e.into()))?;
        // Held until the child is waited for, so the job ends it if Glint ends first.
        let _job = hold(&mut child)?;
        let mut stdout = child
            .stdout
            .take()
            .ok_or(Failure::Unreadable(Unreadable::SevenZipCantExtract))?;
        let went_on = each(item, &mut stdout);
        drop(stdout);
        if !went_on {
            let _ = child.kill();
        }
        let status = child.wait().map_err(|e| Failure::Io(e.into()))?;
        if went_on && !status.success() {
            return Err(Failure::Unreadable(Unreadable::SevenZipCantExtract));
        }
        Ok(went_on)
    }
}

/// A number that no other call in this process returns, for temporary names that also hold the process ID.
fn unique() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    // Process-wide so that no thread repeats a number, which would make two extractions share a folder name.
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_seven_zips_listing() {
        let text = "Path = disc.iso\nType = Iso\nPhysical Size = 1000\n\nPath = EFI\nFolder = +\nSize = 0\nModified = 2024-06-01 12:00:00\nAttributes = D\n\nPath = EFI\\boot\\bootx64.efi\nFolder = -\nSize = 1234\nModified = 2024-06-01 12:30:15.1234567\nAttributes = RA\nEncrypted = -\n\nPath = secret.txt\nFolder = -\nSize = 5\nEncrypted = +\n";
        let (items, names) = parse_listing(text, 100).unwrap();
        assert_eq!(names, ["EFI", "EFI\\boot\\bootx64.efi", "secret.txt"]);
        assert!(items[0].dir && !items[1].dir);
        assert_eq!(items[1].path, "EFI/boot/bootx64.efi");
        assert_eq!(items[1].size, 1234);
        assert_eq!(items[1].attrs & 1, 1, "read-only kept");
        assert_eq!(items[2].attrs & ENCRYPTED, ENCRYPTED);
        // 2024-06-01 12:30:15 UTC.
        assert_eq!(items[1].modified, 1_717_245_015_000);
        assert!(matches!(parse_listing(text, 1), Err(Failure::TooManyEntries(1))));
    }

    #[test]
    fn a_failed_run_is_reported() {
        let status = |code: &str| {
            Command::new("cmd.exe")
                .args(["/d", "/c", code])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .status()
                .unwrap()
        };
        assert!(finished(status("exit 0")).is_ok());
        assert!(matches!(
            finished(status("exit 1")),
            Err(Failure::Unreadable(Unreadable::SevenZipCantExtract))
        ));
    }

    #[test]
    fn a_child_that_already_exited_is_not_a_failure() {
        let mut child = Command::new("cmd.exe")
            .args(["/d", "/c", "exit 0"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        assert!(child.wait().unwrap().success());
        // Windows refuses to put an exited process in a job, which is what hold must not fail on.
        let job = Job::ending().unwrap();
        assert!(job.assign(&child).is_err());
        assert!(hold(&mut child).is_ok());
    }
}
