# The Microsoft Store package

Glint is in the Microsoft Store as an MSIX package ([its page](https://apps.microsoft.com/detail/9NQLRJ3HF1C9)). The
Store signs the package, so it needs no code-signing certificate, and the Store keeps its copies up to date.

## Build it

```
npm run msix                # builds Glint.exe and the service, and packs release/v<version>/Glint_<version>_x64.msix
npm run msix -- --try       # installs a test package, "Glint (test)" in Start (needs Developer Mode)
npm run msix -- --untry     # takes it out, with everything it kept
```

It needs the Windows SDK, which Visual Studio's C++ tools bring. The other options are at the top of
`scripts/msix.mjs`. A release's package is packed by the [Store workflow](../../../.github/workflows/store.yml) from
the files in the released installer, so both carry the same programs.

| File | What it is |
| :--- | :--- |
| `AppxManifest.xml` | the manifest; `scripts/msix.mjs` fills in the identity and the version |
| `store.json` | the identity Partner Center gave the app (**Product management → Product identity**), and its Store ID |
| `listing.json` | the app's page in the Store: what's new, with the version it is about, and for each language the description, the features and the screenshots with their captions |
| `icon.png` | the picture `scripts/msix-assets.ps1` draws the logos from |

## How this copy differs from the installer's

- **The Store updates it.** It never looks for updates itself, and Settings → About says so.
- **Nothing in File Explorer.** Windows keeps a packaged app's registry writes to itself, so *Open in Glint*, *Open
  folders in Glint by default* and *Win+E opens Glint* say that they need the installer's Glint.
- **Start with Windows** is the package's startup task (`GlintTray`, which runs `--tray`). Once Windows' **Startup
  apps** has turned it off, only they can turn it on again.
- **The Jump List** starts it by its alias, `glint.exe`, which stays put as updates come. The package's own folder
  has the version in its name.
- **Instant search** turns on as it does elsewhere, with one administrator approval. Uninstalling a Store app runs
  none of its code, so the service remembers which package turned it on, and removes itself once that package is gone
  ([how](../../../docs/instant-search.md#security-model)). A test package doesn't name itself, so taking it out leaves
  the service where it is.
- **Its data folder** is `com.shado.glint.store`, not `com.shado.shadui-ripgrep`. Windows lets a packaged app read
  the real `%APPDATA%` and `%LOCALAPPDATA%` but keeps what it writes there in an overlay of its own, so a folder
  shared with the installer's copy would hold two versions of everything. The first run fills the Store's folders from
  the shared ones, once (`crates/glint-core/src/host/store_data.rs`).

## Submit a version

`npm run store` sends the package through the [Microsoft Store submission
API](https://learn.microsoft.com/windows/uwp/monetize/create-and-manage-submissions-using-windows-store-services).

```
npm run store                          # says what the Store has and what would change, and sends nothing
npm run store -- --submit              # sends the package and what's new
npm run store -- --submit --listing    # sends the description, the features and the screenshots too
npm run store -- --status              # says where the last submission is
```

The other options are at the top of `scripts/store.mjs`, and `npm run test:store` checks the script against a stand-in
for the Store. The Store workflow runs the same modes on GitHub, and publishing a release submits its package once the
three secrets below are set. Until then, the package is the workflow run's artifact, to upload on Partner Center's
**Packages** page.

The script signs in as a Microsoft Entra application. To make one:

1. In Partner Center's **Account settings → Tenants**, create a Microsoft Entra ID directory, or associate one.
2. In **Account settings → User management**, add a Microsoft Entra application with the **Manager** role.
3. Copy its tenant ID and its client ID, and add a key. The key is shown once, and it expires after a time.
4. Set `PARTNER_CENTER_TENANT_ID`, `PARTNER_CENTER_CLIENT_ID` and `PARTNER_CENTER_CLIENT_SECRET` to the three, as the
   repository's Actions secrets, or as environment variables to run the script on a PC.
