# PathLens for Windows

Launch PathLens.exe with WebView2Loader.dll beside it. The desktop window hosts
the local HTML and JavaScript interface in Microsoft Edge WebView2. Search runs
in Rust using goz-core. No web server or separate browser tab is required.

Without gozd, PathLens starts in Documents. Use **Choose folder** to search another
directory. This mode scans up to 250,000 entries, skips reparse points and
inaccessible entries, and stores its index in memory. Use **Refresh** or **F5**
after changing files. Run with an explicit root to select this mode at startup.

```powershell
.\PathLens.exe --root "C:\Projects" --query "src\**\*.rs"
```

The sidebar lists all Windows drive letters. Select a drive to search it.
Drives outside the service index use the same scan limit as folder mode.
With a trusted gozd running, the sidebar also offers **All locations**. The daemon indexes volume-wide names, sizes and dates for local
users. PathLens does not install or start this service. The included gozd.exe is
optional. Folder mode needs no administrator privileges.

## Search

Enter a pattern or click **+ Filter**. Click a filter to change or remove it.
Click **Direct only** to include subfolders. Select a row and press Enter to
inspect it or reveal it in Explorer. Ctrl+K focuses the search field.

| Search | Matches |
| --- | --- |
| `abc*.pdf` | PDF names starting with abc |
| `abc\*.pdf` | PDF files directly inside folders named abc |
| `abc*\*.pdf` | PDF files directly inside folders starting with abc |
| `abc\*\*.pdf` | PDF files one level below abc |
| `abc\**\*.pdf` | PDF files at any depth inside abc |
| `abc\a?.pdf` | Two-character PDF base names starting with a inside abc |

The filter editor supports simple relative patterns. Use the text box for
advanced goz syntax. The three color buttons switch between Carbon, Paper and
Arctic. Saved searches and the theme are stored in %LOCALAPPDATA%\PathLens.

## Building

Use `cargo build --locked -p goz-gui --bin PathLens --profile fast-gui` on Windows.
GNU builds require a matching WebView2Loader.dll beside the executable and a
MinGW windres tool. The original Win32 interface remains available as the
goz-gui target (PathLens-Classic.exe). The portable builds are unsigned.
