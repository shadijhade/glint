# Security

## Reporting a vulnerability

Please report security problems privately through [GitHub's vulnerability reporting](https://github.com/shadijhade/glint/security/advisories/new), not in a public issue. Include the app version, what an attacker could do, and the steps to reproduce it. You'll get an answer as soon as possible, and credit in the release notes if you'd like.

Only the latest release gets security fixes.

## What's in scope

The parts of the app worth a closer look:

-   **Instant search service** (opt-in). It runs as LocalSystem to read NTFS volumes and answers name searches over a named pipe. Its full security model (reduced privileges, where it's installed, the pipe's ACL and owner check, what the index exposes) is in [docs/instant-search.md](docs/instant-search.md#security-model).
-   **File operations.** Copy, move, delete and rename go through Windows' own shell engine (`IFileOperation`) with the signed-in user's rights; the app doesn't elevate for them.
-   **Updates.** The app installs an update only if its minisign signature verifies with the public key built into the app and names the version being offered (`requireSignedVersion`), so neither a changed installer nor an older one passed off as new gets in; it never installs an older version. The private key never enters the repository: the release workflow signs with it from an encrypted GitHub Actions secret ([how a release is made](CONTRIBUTING.md#releases)). Copies the setup program didn't install don't update themselves.
-   **Bundled tools.** `rg` and `fd` are unmodified official releases, checked against their published SHA-256 digests (see [CONTRIBUTING](CONTRIBUTING.md#updating-a-bundled-tool)). The app runs the copies next to it; only when one is missing (a security tool quarantined it, or `Glint.exe` was copied without it) does it run one installed on the PC, from winget, Scoop, Cargo, Chocolatey or an absolute `PATH` folder. It builds their arguments itself from typed options, so the UI can't pass arbitrary flags to them. pdu's engine isn't a separate program: it's the parallel-disk-usage crate, compiled into `Glint.exe` like every other crate, which runs it in a copy of itself (`Glint.exe --sizes-worker`).
-   **Dependencies.** On every push, [cargo-deny](https://github.com/EmbarkStudios/cargo-deny) checks every crate in the app against RustSec's advisory database and the licenses it may ship under (`deny.toml`), and a commit it finds anything in can't be released. The installer lists every crate with its license ([THIRD_PARTY_CRATES.md](THIRD_PARTY_CRATES.md)).
-   **Previews.** Images, video, audio and PDFs are drawn by the app itself (Media Foundation plays video and audio) from the file on disk. There is no web view in the app (until 0.10 there was), so nothing in a file runs as script. HTML files are shown as text, never rendered, and a PDF is shown only if its bytes are a PDF's (a web page named `.pdf` isn't).
-   **Archives.** Zip, 7z, cabinet and tar files, installer packages and compressed streams are parsed in-process by pure-Rust readers, every read under `catch_unwind`. RAR archives are read by RARLAB's UnRAR (C++) in a process of its own (`Glint.exe --rar-worker`). That process runs at low integrity, so it can read your files but not change them. It can't start other programs, and it's held to 5 GB of memory. If UnRAR crashes, the read fails and Glint keeps running. UnRAR only runs in its test mode: it decompresses and checks files and passes their bytes to Glint, and never writes files or links itself. This doesn't keep code that takes over the process from reading your files or using the network. Extraction keeps every path inside its target folder, cuts each entry off at its declared size, refuses likely zip bombs and checks free space first. No archive is changed in place: files dropped on a zip or 7z go into a new archive, which replaces the old one only once it reads back as written. The limits are in [docs/archives.md](docs/archives.md#safety).

## Code signing and privacy policy

**Code signing policy:** Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org). Glint is applying for this; releases up to 1.0.0 aren't signed yet.

Until they are, get Glint from the [Microsoft Store](https://apps.microsoft.com/detail/9NQLRJ3HF1C9), whose copy Microsoft signs, check a download against the SHA-256 GitHub shows next to it on the release page (Glint's File X-Ray compares a pasted one), or install with Scoop, which checks it for you. For releases after 0.23.0, `gh attestation verify <file> --repo shadijhade/glint` also shows the commit and the workflow run that built an installer or a portable zip.

-   **Team roles (committers, reviewers and approvers):** [Shadi Saadi (`@shadijhade`)](https://github.com/shadijhade) is the sole maintainer, reviewer and release approver.
-   **Privacy policy:** Glint does not collect telemetry, analytics or personal data, and will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it. By itself, Glint only looks for application updates in GitHub Releases (`github.com/shadijhade/glint`) and downloads them, and reads the plugin marketplace's list (`shadijhade.github.io/glint-plugins`) once a day while a plugin from there is installed. The Microsoft Store's copy doesn't look for updates: the Store brings them. The theme gallery and the marketplace come from GitHub when you open them, themes and plugins when you choose one, and optional tools from GitHub or winget when you install them. Before you install a plugin, Glint shows which servers it may reach and which programs it starts.

