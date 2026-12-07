# No Images Produced

A local desktop research workspace for the DOJ Epstein Library. Save PDF references, review documents, and check for related files with alternate extensions.

![Research Desk showing a No Images Produced PDF notice alongside a verified MP4 in a separate window](docs/research-desk-media-preview.png)

*The Research Desk shows the source PDF alongside a verified video opened in a separate window.*

## Download

Get the installer for your system from [GitHub Releases](https://github.com/ItsMikesch/no-images-produced/releases). Each release targets these desktop platforms:

| Platform | Architecture | Package |
| --- | --- | --- |
| Windows | x64 | NSIS installer (`.exe`) |
| macOS | Apple silicon and Intel | Disk image (`.dmg`) |
| Linux | x64 and ARM64 | Debian package (`.deb`) or AppImage |

Windows installers are unsigned. macOS builds are ad-hoc signed and are not Apple-notarized. OS security prompts and inline PDF support vary by platform.

## How It Works

1. Open **DOJ Browser**. Complete the site's prompts yourself if they appear, then search **No Images Produced** under **Search Full Epstein Library**.
2. Use **Import all PDFs on this page** to save every PDF link on the current results page. For more results, return to **DOJ Browser**, go to the next page, and import again. Use **Save PDF** to save one document, or **Add PDFs** in the Research Desk to import pasted URLs or a text file.
3. Select a record in **Research Desk** to preview the PDF, review media findings, or save a note. Star records to find them again under **Favorites**. Turn on **No media scan needed** to skip future media scans for the record. Leave it off for **No Images Produced** notices. Turning it off again makes scanning available.
4. Run **Scan media** on a selected record to probe alternate extensions in its dataset folder. Verified matches include a link you can open or copy. The scanner keeps attempt history and stops if DOJ blocks or redirects the request.
5. Open **Settings** to view every extension, enable categories, add custom formats, or stop a scan after its first verified match.

A “No Images Produced” notice is a clue to investigate. The app requires a separate successful media probe before it displays a verified media link. Imports cover one visible results page at a time, and scans run on one selected record at a time.

## Local Data

The app keeps its library, favorites, summaries, and scan history in SQLite. The database is `research.sqlite3` under the Tauri app-data directory for `com.noimagesproduced.desktop`. The embedded browser keeps its session in the local WebView profile.

This is an independent tool and is not affiliated with the U.S. Department of Justice.

## Develop

Install Node.js and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your operating system, then run:

```sh
npm ci
npm run dev
cargo test --locked --manifest-path src-tauri/Cargo.toml
npm run build
```

In PowerShell, use `npm.cmd` if script execution policy blocks `npm`. Local packages are written to `src-tauri/target/release/bundle`. The tagged GitHub Actions workflow builds packages on Windows, macOS, and Linux and publishes them after every build succeeds.
