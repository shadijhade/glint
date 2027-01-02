//! What the paths of folders say about each other.

/// Where Windows and the programs for all its users are, on a drive.
pub const INSTALLED: [&str; 4] = ["Windows", "Program Files", "Program Files (x86)", "ProgramData"];

/// Folders in which packages and programs are, wherever they stand.
const PACKAGES: [&str; 3] = ["AppData", "node_modules", "site-packages"];

/// The same, where only the folder around it says so.
const PACKAGES_WITHIN: [(&str, &str); 3] = [("scoop", "apps"), ("pkg", "mod"), ("resources", "app")];

/// The path of the folder that something is in: `C:\` for `C:\a`, and nothing for `C:\`.
#[must_use]
pub fn folder_of(path: &str) -> &str {
    match path.rsplit_once('\\') {
        Some((_, "")) | None => "",
        Some((folder, name)) if folder.len() == 2 => path.strip_suffix(name).unwrap_or(folder),
        Some((folder, _)) => folder,
    }
}

/// The path of a folder as the paths of what is in it have it: that of a share can end with a backslash, and theirs count from
/// it without one.
#[must_use]
pub fn as_within(path: &str) -> &str {
    match path.strip_suffix('\\') {
        Some(share) if !share.ends_with(':') => share,
        _ => path,
    }
}

/// Whether `path` is somewhere below the `folder`.
#[must_use]
pub fn is_in(path: &str, folder: &str) -> bool {
    let below = path.strip_prefix(folder);
    below.is_some_and(|below| !below.is_empty() && (folder.ends_with('\\') || below.starts_with('\\')))
}

/// Whether something is where programs and packages of others are installed. What looks like a project there belongs to them,
/// and what looks like a build came with them.
#[must_use]
pub fn is_installed(path: &str) -> bool {
    let is_one_of = |part: &str, names: &[&str]| names.iter().any(|name| part.eq_ignore_ascii_case(name));
    let Some((drive, below)) = path.split_once('\\') else {
        return false;
    };
    let parts: Vec<&str> = below.split('\\').collect();
    let is_letter = drive
        .strip_suffix(':')
        .is_some_and(|letter| letter.chars().count() == 1);
    let is_of_windows = is_letter && parts.first().is_some_and(|first| is_one_of(first, &INSTALLED));
    let is_within = |pair: &[&str]| {
        PACKAGES_WITHIN
            .iter()
            .any(|(folder, name)| is_one_of(pair[0], &[folder]) && is_one_of(pair[1], &[name]))
    };
    is_of_windows
        || parts
            .iter()
            .any(|part| part.starts_with('.') || is_one_of(part, &PACKAGES))
        || parts.windows(2).any(is_within)
}

/// What something at `path` is called by whoever looks into the `folder`: `shop\server`. The folder itself has its name.
#[must_use]
pub fn from<'a>(folder: &str, path: &'a str) -> &'a str {
    if path != folder {
        let below = path.get(folder.len()..).unwrap_or_default();
        return below.strip_prefix('\\').unwrap_or(below);
    }
    match path.rsplit_once('\\') {
        Some((_, name)) if !name.is_empty() => name,
        _ => path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_in_the_one_around_it() {
        assert_eq!(folder_of(r"C:\Code\shop"), r"C:\Code");
        assert_eq!(folder_of(r"C:\Code"), r"C:\");
        assert_eq!(folder_of(r"C:\"), "");
        assert_eq!(as_within(r"\\nas\share\"), folder_of(r"\\nas\share\shop"));
        assert_eq!(as_within(r"C:\"), folder_of(r"C:\Code"));
        assert!(is_in(r"C:\Code\shop", r"C:\Code"));
        assert!(is_in(r"C:\Code", r"C:\"));
        assert!(!is_in(r"C:\Code", r"C:\Code"));
        assert!(!is_in(r"C:\Codes", r"C:\Code"));
    }

    #[test]
    fn what_programs_brought_with_them_is_told_from_what_is_the_persons() {
        for path in [
            r"C:\Windows",
            r"c:\program files (x86)\Tool",
            r"C:\Users\me\.vscode\extensions\one",
            r"C:\Users\me\AppData\Local\App",
            r"D:\code\node_modules\left-pad",
            r"C:\Users\me\scoop\apps\git",
            r"C:\Users\me\go\pkg\mod\x",
            r"D:\Tools\Editor\resources\app",
        ] {
            assert!(is_installed(path), "{path}");
        }
        for path in [
            r"D:\Code\Windows",
            r"D:\Code\apps\scoop",
            r"D:\Code\resources\application",
            r"D:\",
            "D:",
        ] {
            assert!(!is_installed(path), "{path}");
        }
    }

    #[test]
    fn a_project_is_called_by_its_path_from_the_folder_on() {
        assert_eq!(from(r"D:\Code", r"D:\Code\shop\server"), r"shop\server");
        assert_eq!(from(r"D:\", r"D:\shop"), "shop");
        assert_eq!(from(r"D:\Code", r"D:\Code"), "Code");
        assert_eq!(from(r"D:\", r"D:\"), r"D:\");
    }
}
