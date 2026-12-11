//! What the service goes by in Windows: its name in the list of services, its executable, its folders and its pipes.
//! Until 0.21 it went by the names of the app's first releases ([`Names::FORMER`]). Installing the service, or the
//! update such a service takes from the app, moves it to the current ones ([`Names::CURRENT`]; former.rs).

#![forbid(unsafe_code)]

/// The names of one generation of the service.
#[derive(Debug, PartialEq, Eq)]
pub struct Names {
    /// Its name in Windows' list of services, as `sc query` takes it.
    pub service: &'static str,
    /// Its executable's file name, in the app's folder and where it is installed.
    pub exe: &'static str,
    /// The file beside the app's copy of the executable that holds the executable's update signature for this name
    /// (update.rs): a service takes an update only to the name it runs under.
    pub signature: &'static str,
    /// The folder it is installed in, in Program Files, and the one in LocalSystem's local app data that holds its
    /// snapshots and log. Never the app's own folder name: the app installs into a folder of that name in local app
    /// data, LocalSystem's too when a deployment runs its setup as SYSTEM, or in Program Files when its setup runs
    /// elevated, and the service must never share a folder with it.
    pub folder: &'static str,
    /// The pipes it answers on: the first, under the prefix where only administrators and SYSTEM can create a pipe so
    /// nothing else can take the name first, and the second on a Windows without that prefix. The version in the name
    /// changes with incompatible protocol changes.
    pub pipes: [&'static str; 2],
}

impl Names {
    /// The names the service goes by.
    pub const CURRENT: Names = Names {
        service: "GlintIndex",
        exe: "glint-index.exe",
        signature: "glint-index.exe.sig",
        folder: "Glint instant search",
        pipes: [
            r"\\.\pipe\ProtectedPrefix\Administrators\glint-index-v1",
            r"\\.\pipe\glint-index-v1",
        ],
    };

    /// The names it went by until 0.21. The app still reaches a service under them, to hand it the update that moves
    /// it to the current ones; services before 0.6 answer only on the second pipe.
    pub const FORMER: Names = Names {
        service: "ShadUIRipgrepIndex",
        exe: "shadui-index.exe",
        signature: "shadui-index.exe.sig",
        folder: "ShadUI Ripgrep",
        pipes: [
            r"\\.\pipe\ProtectedPrefix\Administrators\shadui-ripgrep-index-v1",
            r"\\.\pipe\shadui-ripgrep-index-v1",
        ],
    };

    /// Both generations, the current one first: the order the app looks for a running service in.
    pub const ALL: [&'static Names; 2] = [&Names::CURRENT, &Names::FORMER];

    /// The registry key under which the service's installer records who may use it.
    #[must_use]
    pub fn parameters_key(&self) -> String {
        format!(r"SYSTEM\CurrentControlSet\Services\{}\Parameters", self.service)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_signature_is_named_after_its_executable() {
        for names in Names::ALL {
            assert_eq!(names.signature, format!("{}.sig", names.exe));
        }
    }

    #[test]
    fn the_two_generations_share_no_name() {
        let (current, former) = (&Names::CURRENT, &Names::FORMER);
        assert_ne!(current.service, former.service);
        assert_ne!(current.exe, former.exe);
        assert_ne!(current.folder, former.folder);
        for pipe in current.pipes {
            assert!(!former.pipes.contains(&pipe), "{pipe}");
        }
        assert_eq!(
            current.parameters_key(),
            r"SYSTEM\CurrentControlSet\Services\GlintIndex\Parameters"
        );
    }
}
