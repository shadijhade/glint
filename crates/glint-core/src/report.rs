//! The diagnostics a bug report carries.

use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::{crash, index, installed_by_setup, packaged, portable, proc, tools};
use glint_index::proto::VolumeState;

/// What a bug report needs (Settings → About → Copy diagnostics): versions, where the tools come
/// from, and instant search's state. No file names, beyond what an error may quote.
///
/// # Errors
///
/// When the task that gathers it fails.
pub async fn diagnostics(app: crate::host::AppHandle) -> Result<String, JoinError> {
    use std::fmt::Write;
    let version = app.package_info().version;
    spawn_blocking(move || {
        let kind = if cfg!(debug_assertions) {
            "dev build"
        } else if packaged() {
            "Microsoft Store package"
        } else if installed_by_setup() {
            "installed by the setup"
        } else if portable::is_portable() {
            "portable"
        } else {
            "Scoop or unpacked"
        };
        let mut out = format!("Glint {version} ({kind})\n");
        let _ = writeln!(out, "{}", glint_index::windows_version());
        for tool in tools::TOOLS.iter().chain([&tools::ENGINE]) {
            let found = tool.located();
            let version = found
                .as_ref()
                .and_then(|(path, _)| tools::version_of(path))
                .unwrap_or_default();
            let from = match found {
                None => "missing".to_string(),
                Some((_, proc::Origin::Bundled)) => "bundled".to_string(),
                Some((path, _)) => path.display().to_string(),
            };
            let _ = writeln!(out, "{}: {version} ({from})", tool.name);
        }
        let _ = writeln!(out, "Phones and cameras: {}", crate::device::told());
        let index = index::info();
        let _ = write!(out, "Instant search: {:?}", index.state);
        if let Some(service) = &index.version {
            let _ = write!(out, " (service {service})");
        }
        if let Some(error) = &index.error {
            let _ = write!(out, ": {error}");
        }
        out.push('\n');
        for v in &index.volumes {
            let _ = write!(out, "  {} {}", v.volume, v.state);
            match v.state {
                VolumeState::Ready => {
                    let _ = write!(
                        out,
                        ", {} items from the {} in {:.0} ms, {} MB",
                        v.files + v.folders,
                        v.source,
                        v.build_ms,
                        v.memory >> 20
                    );
                }
                VolumeState::Scanning => {
                    let _ = write!(out, " {} of {} records", v.progress, v.progress_total);
                }
                VolumeState::Error | VolumeState::Unknown => {}
            }
            if let Some(error) = &v.error {
                let _ = write!(out, ": {error}");
            }
            out.push('\n');
        }
        if let Some(log) = glint_index::log_path() {
            let _ = writeln!(out, "Service log (administrators can open it): {}", log.display());
        }
        if let Some(panic) = crash::last() {
            let _ = writeln!(out, "Last panic:\n{panic}");
        }
        out
    })
    .await
}
