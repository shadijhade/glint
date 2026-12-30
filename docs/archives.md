# Archives

Glint opens archives like folders: zip, 7z and RAR archives, cabinets (`.cab`), tar archives (plain, or compressed as `.tar.gz` or `.tgz`, `.tar.xz`, `.tar.bz2`, `.tar.zst` and `.tar.lz4`), and single compressed files (`.gz`, `.xz`, `.bz2`, `.zst`, `.lz4`). Press `Enter` on one (or double-click it, or middle-click to open it in a new tab), and its folders show in the list or the grid like any others, in either pane and in any tab. Go into its folders, go back up out of it, and use Back, Forward and the address bar as anywhere else: the path goes on into the archive, as in `C:\Downloads\photos.zip\2024\summer`, and the archive shows in the address bar with an archive icon. Type or paste such a path and it opens; tabs in archives come back when Glint starts. An archive inside an archive opens the same way (`backup.zip\old\photos.7z\2019`).

What is in an archive can't be changed there. New folder, Cut, Rename, Delete, Move to the other pane and Open in Terminal are greyed out, a badge takes Open in Terminal's place in the command bar, and their keys only say why. Files can be **added** to a zip or 7z: [drop them on it](features.md#archives-and-disk-images), or drop, paste, copy or move them into its window. Every other archive is **read-only** (*Read-only archive*, says its badge), and so is one inside another, or in a previous version of a folder. To change what's already in an archive, copy it out first.

## Archives by other names

Many files are zips inside:
-   Word, Excel and PowerPoint documents (`.docx`, `.xlsx`, `.pptx`, and their macro and template kinds), and OpenDocument files;
-   Java and Android packages (`.jar`, `.war`, `.apk`, `.aab`);
-   NuGet packages, VSIX extensions, Python wheels, EPUB books, MSIX and AppX packages and Firefox add-ons;
-   KMZ and 3MF files.

`Enter` still opens them in their app. Right-click **Open as archive** to look inside, read-only, or **Extract here** to unpack one into a folder next to it.

### Installer packages

Windows Installer packages (`.msi`) and merge modules (`.msm`) are archives by another name too: `Enter` runs the installer, and **Open as archive** shows what it installs, laid out as the folders it installs into: `Program Files (x86)\Contoso\app.exe`, `Windows\System32\…`. Windows' standard folders are named as they are on a 64-bit PC, the top of the listing standing for the system drive (`System64Folder` is `Windows\System32` and `SystemFolder` is `Windows\SysWOW64`; your own folders, such as AppData, Documents and the Start menu, go by their names). **Extract here** unpacks that tree into a folder next to the package, as an administrative install would, and nothing in the package runs.

The package's own tables say where each file goes (Directory, Component, File) and which cabinet holds it (Media): a cabinet stored in the package, or a `.cab` next to it. Files of an uncompressed installation source are read from next to the package, where its source tree puts them. A file whose cabinet or source file isn't there says so. Patches (`.msp`) and transforms (`.mst`) hold changes to a package rather than files, and say so. A package found by its bytes under another name opens too, but other compound files (old Word and Excel documents are) don't. Of ten packages in this PC's Package Cache, every file still installed from them (2,858) extracts to the same bytes as the installed copy, at the same path.

Glint goes by a file's first bytes, not its name. A renamed zip (`data.bin`), or a zip inside a zip under another name, opens all the same once a path goes into it: through Open as archive, a path you type or paste, or a tab that comes back. Glint reads the first 4 KB of the file to tell, and only after the path has failed as a folder, so plain folders never pay for it.

## Tar archives and compressed files

-   **A plain `.tar`** keeps no list of its entries: each file has a header just before its data. Glint reads them header by header and skips the data in between, so a tar opens nearly as fast as a zip.
-   **A compressed tar** (`.tar.gz` and the others) has to be decompressed from start to end to find those headers. Glint does that once, the first time it's opened, and then keeps its list of entries in memory like any archive's. When that takes more than a moment, a notice says how far along it is, with **Stop**. Selecting one over 64 MB doesn't read it: the preview pane gives its size and says that opening it reads it whole.
-   **Getting a file out** of a compressed tar means decompressing everything stored before it, as in a solid 7z, so a selection is extracted in one pass, in the order stored.
-   **A single compressed file** opens as a folder holding the one file it unpacks to: `app.log.gz` holds `app.log`. An `.xz` file says how big that is in its index, and `.zst` and `.lz4` files usually do in their headers. A `.gz` or `.bz2` file doesn't, so Glint decompresses it once to find out, with the same progress and Stop. **Extract here** writes the file next to it, as `gzip -d` would, and keeps the compressed one.
-   **What a tar holds.** Files and folders, with long names (GNU tar's, and POSIX's PAX headers), sizes past 8 GB and exact times. A symlink is extracted as a small file holding where it points, as zips' links are, and a hard link as a copy of its target. Sparse files and files split across tar volumes are listed but can't be extracted, and say so. Devices and pipes are left out.
-   **By their bytes here too.** A `.gz` that holds a tar opens as a tar, and a `.tar.gz` that isn't compressed opens as a plain tar.

## What works in an archive

-   **The list and the grid**, with names, uncompressed sizes, dates, and every folder's total (sort by size works). Hidden and system items stay hidden unless you show them, as on disk.
-   **Previews.** Text and code are read straight out of the archive (only the start of the file). Pictures, videos, sound and PDFs are shown from a temp copy of the one file, extracted when you select it. Quick Look (`Space`) the same.
-   **An archive's own preview** is a summary, how many files and folders it holds and how big they are once extracted, over the list of what's in it (a big compressed tar that isn't open yet says only its size). The list is gone through right there, in the pane or in Quick Look, and the tab stays in its folder: a click, or `Enter`, goes into a folder or into an archive in the archive, and shows a file. The bar over it leads back (`Backspace`), and in the pane to the files beside it (the arrows, `Home` and `End`). From the pane `Space` opens the item in Quick Look, and `Ctrl+C` copies it out in either. What needs a password asks for it there. **Open like a folder** goes to the folder on screen in the tab.
-   **Thumbnails** in the grid (and the list's small ones) are made from temp copies too. In a solid 7z, where getting at a file means decompressing everything before it in its block, the pictures on the way are kept as well, so one read serves the whole screenful. Programs and shortcuts keep their type's icon: nothing is unpacked only for one of theirs.
-   **Opening a file** (`Enter`, Open with…, Open with your editor) extracts it to a temp copy and opens that. The copy is read-only, so an app that edits it says so instead of saving changes that would go nowhere.
-   **Copying out.** **Copy** (`Ctrl+C`) extracts the selection, folders with what's in them, and puts the copies on the clipboard, to paste here or in File Explorer. **Copy to the other pane** extracts the selection and copies it into the other pane's folder. **Dragging** items out extracts them and drags the copies (as copies, never a move). A big extraction shows its progress and can be stopped. What was extracted is then copied like any other file, so *Replace or Skip* and a big copy's progress are Windows' own. Each copy keeps the date it has in the archive.
-   **Name search** (`Enter` in the search box) searches the archive's folders from its list of entries, with the same rules as everywhere else; the status bar says *zip · 13 found in 10 ms*.
-   **Folder sizes and the disk usage map** come from the archive's own list of entries, at once.
-   **Live.** An archive that changes on disk while it's open (a download finishing, a backup tool rewriting it) is read again.
-   **Extract here** (right-click an archive on disk) extracts all of it, with every check below, straight into a new folder next to it named after it (`photos` for `photos.zip` or `photos.tar.gz`, `photos (2)` if that's taken). An archive that holds nothing but one folder of that name comes out as that folder, not as a folder in a folder. It shows its progress and can be stopped; stopped or failed, the folder goes. Files that can't be extracted are left out and named.
-   **Compress to** (right-click files and folders on disk) writes a **Zip file** (Deflate, zip64 only for an entry that needs it), a **7z file** (LZMA2) or a **tar.zst file** (Zstandard) next to them, or in the other pane's folder, named after the first one, with the files' dates and without following junctions or symlinked folders. **With a password…** encrypts a zip or a 7z with AES-256 (a 7z's file names are encrypted too). Progress and stopping work the same; a file that can't be read is left out and named. `Ctrl+Z` takes back either.
-   **The originals** go to the Recycle Bin after that, or once they're added to an archive, if you ask for it ([when](features.md#archives-and-disk-images)). The archive is read back from the disk first, each new entry to its end, where its checksum is, and then the originals are looked at once more. One goes only if the archive has all of it, with the sizes and dates it has now: a folder with a file that was left out, was written to meanwhile, or came later, stays. `Ctrl+Z` brings them back, and again takes a new archive away.

## How it's read

A zip keeps a list of its entries at its end, the central directory, and a 7z has one in its header. That list is all Glint reads to show an archive: names, sizes, dates and attributes, with nothing extracted. It's read once, into a tree of folders kept in memory while the archive is in use (the archives used most recently, up to three million entries in all), and every folder in it lists from there in a fraction of a millisecond. The archive is read again when its size or date changes.

-   **zip** is read with [zip](https://github.com/zip-rs/zip2) (zip-rs), the maintained successor of the original crate, which is fuzzed and spots overlapping entries. It reads the central directory a few bytes at a time with a seek between, which takes 150 ms for 50,000 entries straight from the file, so Glint reads the end of the file once and serves those reads from memory: 13 ms. Names in UTF-8 (flagged so or not) are read as such; older ones are in your PC's OEM code page, as File Explorer and 7-Zip read them. Dates come from the NTFS or Unix timestamps when the zip has them, else from its local date and time. Methods: stored, Deflate, Deflate64, BZip2, LZMA, XZ, PPMd, Zstandard (method 93, as WinZip and Python 3.14 write it, and its old number 20), and the old Shrink, Reduce and Implode.
-   **7z** is read with [sevenz-rust2](https://github.com/hasenbanck/sevenz-rust2), the maintained fork of sevenz-rust, hardened against crafted headers. Methods: LZMA, LZMA2, PPMd, BZip2, Deflate, LZ4, copy, and the BCJ, BCJ2, ARM and Delta filters, and Zstandard as 7-Zip ZS and NanaZip write it, which Glint decodes itself (after any of the filters but BCJ2), checking each file's CRC32.
-   Both are pure Rust. zip-rs's and sevenz-rust2's Zstandard is C, so Glint decodes Zstandard zip entries and 7z blocks itself with [ruzstd](https://github.com/KillingSpark/zstd-rs), a pure Rust decoder:
    -   frame by frame, skipping skippable frames, and checking each frame's checksum and the entry's CRC32;
    -   with windows of at most 256 MB. zstd's own levels use 8 MB or less, and only `--long` goes past 128 MB.
-   **tar** is read by Glint itself rather than with the [tar](https://github.com/alexcrichton/tar-rs) crate, which reads a GNU long name or a PAX header into memory at whatever size it says it is.
-   **Compressed streams** are decompressed in pure Rust too: gzip by [flate2](https://github.com/rust-lang/flate2-rs) on [zlib-rs](https://github.com/trifectatechfoundation/zlib-rs), xz by [lzma-rust2](https://github.com/hasenbanck/lzma-rust2), bzip2 by [bzip2](https://github.com/trifectatechfoundation/bzip2-rs) on libbz2-rs-sys, Zstandard by ruzstd and LZ4 by [lz4_flex](https://github.com/PSeitz/lz4_flex). These were in the build already for zip-rs, except lz4_flex.
    -   Several gzip members, bzip2 or xz streams, or Zstandard or LZ4 frames one after another (as pigz and `zstd -T` write them) read as one file.
    -   Their checksums are checked. A tar's checksum is the stream's, at its very end, and covers every file in it: the first read of a compressed tar goes on past the tar's end to check it before anything is listed, and a single compressed file is always read to its end.
-   **RAR** (RAR 4 and 5) is read with [rars](https://github.com/bitplane/rars), in pure Rust too. It runs in a process of its own (`Glint.exe --rar-worker`), which only decompresses files, checks their checksums and hands the bytes over: it never writes a file or makes a link itself. Names are made safe by Glint as for any archive.
    -   A solid archive is one block, read through in order like a solid 7z.
    -   Volumes are followed: `photos.part2.rar` opens the set from `photos.part1.rar` (`.r00` from `.rar`), and a file that goes on into a volume that isn't there says so.
    -   Password-protected files show a lock; an archive whose names are encrypted too says so when it's opened.
    -   Hard links and file copies read their target's bytes; symlinks are small files holding where they point.
    -   Each listing, and each read of one or more files, starts a worker, which ends with it. Before the worker opens the archive it lowers itself to low integrity: Windows lets it read your files but not change them. It can't start other programs, is held to 5 GB of memory, and ends with Glint. If it crashes, the archive is reported as damaged and Glint keeps running. Glint checks what the worker sends as it does any archive's data.
    -   The archive's path and password go to the worker through a pipe, never on its command line, which other programs can read. The password is encrypted on its way there.
    -   Starting a worker adds about 35 ms (a debug build on the development PC).
    -   The damaged-archive tests flip and cut RAR 4 and 5 archives byte by byte, as for the others.
-   **Cabinets** (`.cab`), Windows' own format for drivers, updates and what MSI packages install, are read by Glint itself. A cabinet's folders are compressed streams, and the cab crate decompresses one from its start for every file it reads, which is quadratic for the thousands of files in an MSI's cabinet; Glint reads each folder once, front to back, for everything wanted from it. Methods: stored, MSZIP (Deflate, by flate2) and LZX (by [lzxd](https://github.com/Lonami/lzxd), pure Rust); Quantum, from the 1990s, is listed but not read. Each data block's checksum is checked when it has one. Of a set split across several cabinet files, what's whole in one reads; what goes on into the next, or comes from the one before, says so. Nine cabinets from Windows itself (stored, MSZIP and LZX: 483 files, 75 MB) extract byte for byte as Windows' own `expand` does.

Names are made safe for Windows once, as the tree is built: characters Windows doesn't allow become `_` (as 7-Zip does), trailing dots and spaces go, device names such as `CON` get a `_` in front, and `.`, `..`, empty parts, leading slashes and drive letters are dropped. What's listed is exactly where an entry would be extracted to. When names clash (ignoring case, as Windows does), the later entry wins, as extracting them in order would, and a folder wins over a file.

## Safety

-   **No zip slip.** Every extracted path is built from those safe names below the folder it's extracted to, and checked once more before anything is written. Links in an archive are extracted as plain files.
-   **The download mark stays.** What comes out of an archive that Windows marked as downloaded, extracted, copied, dragged or opened, is marked as the archive is. So Windows asks before such a program runs, and Office opens such a document in Protected View. **Unblock** the archive first, and what comes out of it has no mark. A USB stick in FAT32 or exFAT can't keep one either.
-   **Zip bombs.** Each entry is cut off at the size the archive declares, and one that holds more (or less) fails. An entry that would expand more than 1,000 times over what's stored of it is refused once it's bigger than 64 MB (deflate tops out near 1,032 times, so real files don't come close). A zip whose entries share compressed data, the overlapping-entries bomb, lists but doesn't extract. An extraction that wouldn't fit on the drive doesn't start. What Glint extracts into a folder of its own, to open or to copy it, also leaves 1 GB free there. An archive inside an archive opens up to 4 GB. Archives with more than two million entries don't open.
-   **7z headers.** A 7z's list of entries is usually compressed itself. Glint reads how big it says it unpacks to before reading it, and refuses one over 512 MB, so a crafted few-kilobyte header can't take all the memory.
-   **Tar headers.** Every header's checksum must add up. A GNU long name over 64 KB or a PAX header over 1 MB is refused: a crafted tar can say one is gigabytes long.
-   **Streams.** A compressed tar or file read whole (to list it, or to find its size) is stopped as a bomb once what comes out passes 64 MB at more than 1,000 times what's been read. xz and Zstandard streams that need more than 256 MB of memory to decompress are refused.
-   **Cabinet blocks** hold at most 32 KB once decompressed, and one that comes out bigger or smaller than it says is damage.
-   **What happens on its own stays small.** A thumbnail extracts at most 64 MB (counting what comes before the file in a solid 7z block), and a preview at most 1 GB; past that the preview says so, and nothing is extracted until you open or copy the file.
-   **Password-protected entries** show a lock, and their preview (and Quick Look) asks for the password: zips with ZipCrypto or AES, 7z's AES, and RAR 4 and 5. A 7z or RAR whose list of files is encrypted too asks when you open it, and in its own preview. The password is tried first (on the file's first bytes, or the list of files) and kept only once it opens it, for that archive and [no longer than it's used](#what-glint-keeps-of-a-password); the archive is then read again without its locks. It's one password per archive: a file under another one asks again, and the new password replaces the old.
-   **Damaged archives** are an error message, never a crash: every read runs under `catch_unwind`, and the tests flip and cut real archives byte by byte. Once a decompressor reports damage it isn't asked for more (an xz decoder looped forever when it was, on a file with one bad byte).
-   **No archive is changed in place.** Windows' own zip folders accept copies and deletes inside a zip; Glint's file operations refuse any path that goes into an archive, whatever asks. Files added to a zip or 7z go into a new archive written next to it, which takes its place only once it reads back as written, and only if no other program has changed the old one meanwhile.

## What Glint keeps of a password

-   **It's encrypted while it's kept.** Windows encrypts it, for the running Glint alone (`CryptProtectMemory`), so nobody can read it in what Windows writes of Glint's memory to the pagefile or to the report of a crash. It's decrypted only while an archive is read with it, in memory that Windows is asked to keep out of the pagefile, and which is wiped right after.
-   **Its copies are wiped.** On its way from the keyboard to a cipher a password is copied many times: by the text box and its undo, and by what reads the archive. While one is typed or used, Glint wipes the memory that it gives back, and then the stack that it was read on. The key that a 7z makes of its password goes the same way. The tests look for both in all of the process's memory.
-   **It's forgotten** when Glint's window closes (also when Glint goes on in the tray), before the PC sleeps or hibernates, and once nothing has used it for 15 minutes. Reading the archive uses it, and so does playing something from it, or looking at it: it's on screen, and somebody is at the PC. What was read with it goes as well: the archive in memory, and the temp copies of its password-protected files. The archive has its locks again then, and asks for the password.
-   **Thumbnails** of password-protected files don't go to Windows' thumbnail cache, which is on the disk.
-   **What stays:** a file that you opened in another program, or that's on the clipboard, is a copy in the temp folder [as from any archive](#where-the-temp-copies-go), without a password. Temp copies are deleted, not written over. While an archive is being read, its password and what comes out of it are in memory as they are, and what was shown of a file, such as its text, isn't wiped when its preview goes.
-   **A 7z that Glint makes** has its password hashed half a million times to make the key, as 7-Zip does it. That's what each guess at the password costs.

## Where the temp copies go

Everything extracted lands in `%TEMP%\Glint\archives` (a portable Glint has [a folder of its own](portable.md) there, which goes when it quits):

-   `s<process id>-<time>`: this run's copies, for previews, thumbnails, opened files, archives inside archives, and copies to the other pane on their way (deleted as soon as they're copied). A lock file in it, held while Glint runs, keeps another running Glint from deleting it. It's emptied when Glint closes; what another app still has open stays until the next start. The copies of password-protected files are in a folder of their own in it (`protected`), and go as soon as Glint forgets the password, but for those opened in another program.
-   `out\<time>-<n>`: copies put on the clipboard or dragged out, which other apps read after Glint has handed them over (a paste can come long after the copy, even after Glint has closed). They're deleted once they're no longer on the clipboard: when Glint next starts, or an hour after they were made, when the next one is. If the clipboard can't be read then, they stay until the next time.

## How fast

Release build, Intel Core Ultra 7 265K, NVMe SSD, Windows 11, a fresh start of the app for each run (so the archive wasn't in Glint's memory), the preview pane hidden (so nothing read the archive before `Enter`), median of 5 runs, timed by the status bar from `Enter` to the folder on screen:

| Archive | Entries | Opened (on screen) | Of which reading its list of entries |
| :--- | ---: | ---: | ---: |
| A zip of 50,000 files in 4,001 folders | 54,001 | 57 ms | 47 ms |
| The same files in a solid 7z | 54,001 | 60 ms | 52 ms |
| A folder of 500 subfolders in either, after that | 500 | 7.8–8.9 ms | 0.2 ms |

The status bar shows it for every folder in an archive: *zip · 54,001 items read in 49 ms · shown in 57 ms* the first time, *zip · read in 0.2 ms · shown in 8.8 ms* after that. In the grid, a folder of 4 photos inside a zip had its thumbnails 98 ms after opening (extracted, then made by Windows), and from a solid 7z in 279 ms (one read through the block for all of them).

## In the code

-   `crates/glint-core/src/archive/mod.rs`: shared limits (`CACHE_NODES`, `PREVIEW_BUDGET`, `THUMB_BUDGET`, `NESTED_MAX`), `Failure`, archive cache state and cleanup (`sweep`, `finish`, `is_staged`, `gunzip`), and the public archive API re-exports.
-   `locate.rs`: where a path goes into an archive (`locate`), finding one by its first bytes (`sniff`), `is_archive_name`, `is_inside`, `maybe_inside` and `is_read_only`.
-   `open.rs`: the archives read into memory (`opened`, by path, size and date, kept while in use), entering nested archives (`enter`, `spot`), and first-read progress and cancellation (`archive_progress`, `cancel_archive_read`).
-   `listing.rs`: listing a folder (`list`), resolving a typed path (`resolve`), and summarizing an archive for the preview pane (`archive_peek`).
-   `copies.rs`: single entries extracted on demand (`archive_extract`, `read_prefix` for text previews, and `thumbnail_source`).
-   `sizes.rs`: `folder_sizes` and disk-usage maps (`usage`) from an archive's own sizes.
-   `search.rs`: `search` inside archives, matching fd's query rules.
-   `unlock.rs`: `archive_unlock`, testing a password against the archive before keeping it.
-   `staging.rs`: the operations a tab runs with progress and Cancel (`archive_stage`, `archive_extract_here`, `archive_compress`, `archive_add`, `cancel_archive_stage`, `archive_unstage`).
-   `read.rs`:
    -   the formats (`Format`: what a name claims, what the first bytes say, the code the UI knows each by);
    -   every format behind one interface (`Source`);
    -   names and dates.
-   `read/sevenz.rs`: 7z: the header check, what each block holds, and a block's entries read in order.
-   `image.rs`: disk images and installers read through 7-Zip (`7z.exe` with `7z.dll`: ISO, IMG, VHD/VHDX, VMDK, QCOW2, VDI, DMG, WIM/ESD, ext, APFS, HFS, squashfs, NSIS, DEB, RPM, CPIO and CHM).
-   `stream.rs`: tars and single compressed files (`StreamSource`); the first read of a whole stream, with its progress, Stop and bomb check (`Scan`); entries read in one pass.
-   `tar.rs`: the tar header walker, with its limits.
-   `cab.rs`: cabinets: the header, folders and files, the block checksum, and a folder's stream decompressed block by block (`FolderReader`).
-   `rar/`: RAR.
    -   `mod.rs`: listing, the first volume of a set, and the passes that read entries, from what a worker says.
    -   `worker.rs`: the worker process: what it is asked, the frames it answers with, and the limits it runs under.
    -   `reader.rs`: the rars crate, which only the worker calls: a set's volumes followed, entries counted the same way for the list and for reading, and what its errors mean.
-   `msi.rs`: installer packages: their tables read with the [msi](https://github.com/mdsteele/rust-msi) crate, the installed tree (`path_of`, with the standard folders' names), where each file's bytes are (`Place`), and reading them from embedded or external cabinets or loose files.
-   `codec.rs`: the codecs by their first bytes, the sizes xz, Zstandard and LZ4 files state, Zstandard frames, fused decoders and the CRC32 check.
-   `tree.rs`: safe names, the folder tree, totals and natural order.
-   `extract.rs`: temp folders and their cleanup, and writing an entry within its declared size.
-   `damage.rs`: localized `Damage` and `Bomb` error messages.
-   `passwords.rs`: the passwords kept, what uses them, and forgetting them with what was read (`forget_passwords`). `crates/glint-explorer/src/explorer/passwords.rs` says when, and shows what's locked again. The encryption is `glint-win`'s `security/secret.rs`, and what wipes memory its `memory.rs`.
-   `compress.rs`: writing a zip (Deflate), 7z (LZMA2) or tar.zst (Zstandard), with optional AES-256 passwords for zip and 7z.
-   `pack.rs`: shared helpers for gathering disk files, generating `.glint-marks`, dating entries, and reading with progress and Cancel when writing archives.
-   `add.rs`, `add/sevenz.rs` and `add/place.rs`: adding files to a folder of a zip or 7z: the entries already there copied as they are stored, the new ones packed as Compress packs them, and the archive's marks merged with theirs.
-   `whole.rs`: which of the files and folders that were packed the archive holds whole, asked before the originals go.
-   `promised.rs`: virtual/promised files from the clipboard or drag-and-drop without disk paths (`clipboard_promises`, `clipboard_stage`, `dropped_stage`, `receive`).
-   `tests.rs`, `proptests.rs` and `fixtures/` (made with 7-Zip 26.04: encrypted zips and 7z files, a solid 7z and a zip with non-ASCII names, a zip with names in the OEM code page): listings, nesting, previews, staging, zip slip, bombs, encrypted, damaged and real-world archives; tars in every codec (written in the tests), their links, single compressed files, Extract here, stream bombs and Stop; 7z files in Zstandard (alone, after BCJ, after Delta) and LZ4, written by sevenz-rust2 in the tests (with the C Zstandard library, which only the tests build); cabinets with 300 files in an MSZIP folder and a stored one (written by the cab crate in the tests), a damaged block, Quantum; installer packages written with the msi crate (standard folders, "." folders, a loop in the parents, embedded, external and missing cabinets, loose files of the wrong size or missing, a merge module, a patch, one found by its bytes). `proptests.rs` runs property tests damaging sample archives and format prefixes to verify reading never panics. `cargo test --release -- --ignored --nocapture lists_50000` times a 50,000-entry zip.
-   The RAR fixtures are from [libarchive](https://github.com/libarchive/libarchive)'s tests (BSD 2-clause; made with WinRAR), uudecoded: `rar4.rar` (`test_read_format_rar`), `rar4-encrypted.rar` and `rar4-encrypted-names.rar` (`…rar4_encrypted`, `…rar4_encrypted_filenames`), `rar5.rar` (`…rar5_compressed`), `rar5-solid.rar` (`…rar5_multiple_files_solid`), `rar5-encrypted.rar` and `rar5-encrypted-names.rar`, `rar5-hardlink.rar`, and `rar4-volumes.part1.rar` to `part3` (`test_rar_multivolume_single_file`). The tests check their files against what 7-Zip extracts from them.
-   The cabinet fixtures were made with Windows' `makecab`: `cab-lzx.cab` from `docs\readme.txt` (60 lines) and `config.ini` (40) with `CompressionType=LZX` and `CompressionMemory=21`; `cab-split1.cab` and `cab-split2.cab` from `whole.txt` (exactly 32 KB, one MSZIP block), `noise.bin` (5,000 bytes that don't compress) and `config.ini` with `CompressionType=MSZIP` and `MaxDiskSize=4096`. The tests rebuild the same text to compare.
-   The UI side:
    -   The UI reads a listing's archive (`Listing.archive` in `crates/glint-model/src/entries/mod.rs`: where it is in the path, its format, its entry count, how long reading it took) and the `IN_ARCHIVE`, `ENCRYPTED` and `UNREADABLE` attribute bits of its entries.
    -   `crates/glint-model/src/archives.rs` lists the formats by code, which extensions `Enter` opens and which "Open as archive" offers. `crates/glint-explorer/src/explorer/archive.rs` has copying out (`extracting`, `drag_from_archive`) and opening, and the read-only guards (`read_only_notice` in `explorer/open.rs`) are called from the operations that would change what is in an archive. `into_archive.rs` beside it adds to one, and recycles the originals.
    -   In `crates/glint-views/src/components/preview`, `archive.rs` is an archive's preview, `walk.rs` where it is in the archive (the pane and Quick Look go through it together), `frame/walked.rs` the bar over a file in it, and `handover.rs` puts the file in the archive's place and back.
