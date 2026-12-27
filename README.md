<h1 align="center">InSight</h1>
<p align="center"><strong>Every File in Sight</strong></p>
<p align="center">
  <strong>Windows x64 · v0.10.1</strong><br>
  <a href="https://github.com/hossein-asadi-dev/InSight/releases/download/v0.10.1/InSight-v0.10.1-x64.msi"><strong>Download installer (.msi)</strong></a> ·
  <a href="https://github.com/hossein-asadi-dev/InSight/releases/download/v0.10.1/InSight-v0.10.1-portable-x64.zip"><strong>Download portable (.zip)</strong></a>
</p>
<p align="center">
  <a href="#install">Install</a> ·
  <a href="#search-by-example">Search examples</a> ·
  <a href="#themes">Themes</a> ·
  <a href="docs/DESIGN.md">Index design</a> ·
  <a href="LICENSE">MIT license</a>
</p>

InSight is a Windows file search app that turns path patterns into editable filters. Search across fixed NTFS drives as you type, or pick a single folder and start searching without administrator access.

Type **`src\*.rs`** and InSight shows three filters — **Folder is src**, **Extension is rs**, and **Direct only**. Click the last one to include subfolders without rewriting the query.

[![InSight in Carbon showing 141 Rust files directly inside src folders and the three corresponding filters](docs/screenshots/carbon.png)](docs/screenshots/carbon.png)

## Features

- **Visual search.** Start with a pattern or use **+ Filter**. Click a filter to edit or remove it.
- **Flexible scope.** Search **All locations** at once, narrow the results to a drive, or choose a folder from the sidebar.
- **Live results.** The optional Windows service follows the NTFS change journal so indexed searches reflect new, renamed, moved, and deleted files.
- **Large result sets.** InSight loads 256 results at a time as you scroll. There is no 250,000-entry cutoff.
- **Saved searches.** Keep frequently used patterns in the sidebar. InSight saves them and your theme in `%LOCALAPPDATA%\InSight`.
- **Windows context menu.** Right-click a file or folder, or press **Shift+F10**, to access Shell commands such as Rename and Properties.
- **System tray.** Close the window to hide it. Click the tray icon to restore it or right-click and choose **Exit InSight** to quit the desktop app. The indexing service keeps running.
- **File details.** Select a result and press **Enter** to inspect its path, size, and modification time or reveal it in File Explorer.

## Install

Both downloads require **Windows 10 or 11 (x64)** and the [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/).

- **[Windows installer](https://github.com/hossein-asadi-dev/InSight/releases/download/v0.10.1/InSight-v0.10.1-x64.msi)** — Run the MSI as an administrator, then open InSight from Start. It installs the automatic index service and uses the same service name and installation directory as goz. It can replace an existing goz installation. On shared PCs, review the [metadata access policy](docs/SECURITY.md) first.
- **[Portable ZIP](https://github.com/hossein-asadi-dev/InSight/releases/download/v0.10.1/InSight-v0.10.1-portable-x64.zip)** — Extract the entire archive and run `InSight.exe` alongside `WebView2Loader.dll`. No administrator access is required. InSight uses an existing index service if available. Otherwise, select **Choose folder** and press **F5** to rescan after changes. Preferences and the WebView2 profile are stored in `%LOCALAPPDATA%\InSight`.

**Upgrading from v0.10.0?** Exit InSight from the tray if it is running. The smaller MSI installs only InSight and the indexing service. Upgrading removes the previous MSI's classic interface and command-line client. Keep the earlier package if you rely on either tool.

The application and MSI are unsigned. Compare the output of `Get-FileHash .\InSight-v0.10.1-x64.msi` or the equivalent ZIP command with [SHA-256 checksums](https://github.com/hossein-asadi-dev/InSight/releases/download/v0.10.1/SHA256SUMS.txt).

## Build from source

You need [Git for Windows](https://git-scm.com/download/win), [Rust 1.94 or later](https://www.rust-lang.org/tools/install) with the x64 MSVC toolchain, and [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with **Desktop development with C++** and a Windows SDK.

### 1. Build and launch

Run these commands in a regular PowerShell window.

```powershell
git clone https://github.com/hossein-asadi-dev/InSight.git
cd InSight
cargo build --locked --profile release-gui -p goz-gui --bin InSight
.\target\release-gui\InSight.exe
```

Without the index service, InSight starts in **Documents**. Click **Choose folder** to scan another directory. This mode skips unreadable entries and reparse points. Press **F5** to rescan after files change.

### 2. Enable live search across drives (optional)

From the repository root, build the indexing service in your regular terminal.

```powershell
cargo build --locked --release -p goz-daemon --bin gozd
```

> [!IMPORTANT]
> The service reads NTFS file tables with elevated privileges. Any local user can search indexed names, paths, sizes, and dates, including metadata for files they cannot open. File contents are not indexed. Review the [security model](docs/SECURITY.md) before enabling this on a shared PC.

Open **PowerShell as Administrator** in the repository root and run the following commands.

```powershell
.\target\release\gozd.exe install
.\target\release\gozd.exe status
```

Restart InSight as your regular user. **All locations** searches the indexed fixed NTFS volumes together. Results may be incomplete while the first index builds. The **InSight File Index** service starts automatically with Windows.

To remove the service, run `.\target\release\gozd.exe uninstall` from an elevated PowerShell window in the repository root. Folder search remains available.

## Search by example

A backslash separates a folder from a filename. Compare the first two patterns to see how one character changes the search.

| Pattern | What it finds | Example match |
| --- | --- | --- |
| `abc*.pdf` | PDF filenames beginning with `abc` | `Reports\abc-2026.pdf` |
| `abc\*.pdf` | PDFs directly inside a folder named `abc` | `abc\invoice.pdf` |
| `abc*\*.pdf` | PDFs directly inside folders whose names start with `abc` | `abc-west\invoice.pdf` |
| `abc\*\*.pdf` | PDFs exactly one folder below `abc` | `abc\April\invoice.pdf` |
| `abc\**\*.pdf` | PDFs anywhere under `abc`, including nested folders | `abc\2026\April\invoice.pdf` |
| `abc\a?.pdf` | PDFs with a two-character base name starting with `a` inside `abc` | `abc\a7.pdf` |

Press **Ctrl+K** to focus the search box. Use **↑** and **↓** to move through results. Choose **Save search** to reuse a query later.

You can also launch a folder search directly from PowerShell. Replace `C:\Projects` with an existing directory. An explicit `--root` uses folder scanning even when the service is running.

```powershell
.\target\release-gui\InSight.exe --root "C:\Projects" --query "src\**\*.rs"
```

## Themes

Use the three color buttons at the bottom of the sidebar to switch themes. The Windows title bar follows your selection. [Carbon](docs/screenshots/carbon.png), shown above, pairs a dark background with amber accents. Click either light theme below to view it at full size.

| Paper · warm white and green | Arctic · cool white and blue |
| :---: | :---: |
| [![Paper theme with green filters and a warm white title bar](docs/screenshots/paper.png)](docs/screenshots/paper.png) | [![Arctic theme with blue filters and a cool white title bar](docs/screenshots/arctic.png)](docs/screenshots/arctic.png) |

## Under the hood

InSight is a fork of [goz](https://github.com/mustafaahci/goz) by Mustafa Ahci. The desktop app hosts its local interface in WebView2. The Rust client sends queries to `gozd` over a Windows named pipe. The service builds an in-memory index from NTFS file records and follows the USN change journal to keep it current.

Explore the [desktop guide](InSight.md), [index design](docs/DESIGN.md), [goz command-line reference](docs/USAGE.md), or [classic Win32 client](crates/goz-gui/README.md).

## License

InSight is available under the [MIT License](LICENSE).
