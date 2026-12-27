# InSight for Windows

**Every File in Sight**

Launch InSight.exe from the extracted folder. Keep WebView2Loader.dll beside it if supplied. The desktop window hosts
the local HTML and JavaScript interface in Microsoft Edge WebView2. Search runs
in Rust using goz-core. No web server or separate browser tab is required.

With the trusted InSight File Index service (goz) running, InSight starts in **All locations**.
It searches indexed NTFS volumes together. Choose a drive or folder in the sidebar
to narrow the scope. WebView2 receives live query updates from the Rust client,
which subscribes to gozd volume changes. Results load in pages of 256 as you
scroll. The page size does not limit the number of matches.

The service runs automatically after Windows starts. To set it up on another PC,
run `.\gozd.exe install` once from an elevated terminal, then launch InSight as
your regular account. To remove the service, run `.\gozd.exe uninstall` elevated.
Local users can search volume-wide names, sizes and dates. File contents are
not indexed.

Without gozd, InSight starts in Documents. Locations outside the service index
and explicit `--root` launches use an in-memory folder scan that skips reparse
points and unreadable entries. Use **Refresh** or **F5** for changes in this mode.
Neither mode has a 250,000-entry cap.

```powershell
.\InSight.exe --root "C:\Projects" --query "src\**\*.rs"
```

## System tray

Closing the window keeps InSight in the Windows notification area. Click its
icon to restore the window, or right-click for **Open InSight**, **Hide window**
and **Exit InSight**. Windows may put the icon under **Show hidden icons**.
Starting InSight again restores the main window. Exiting the desktop app
leaves the indexing service running.

## Search

Enter a pattern or click **+ Filter**. Click a filter to change or remove it.
Click **Direct only** to include subfolders. Select a row and press Enter to
inspect it or reveal it in Explorer. Ctrl+K focuses the search field.

Right-click a file or folder in the results, or press Shift+F10 on the selected
result, to open the Windows Shell menu. Hold Shift while right-clicking for
extended commands. Available actions depend on the item and installed Shell
extensions. Choose Rename to edit the name, then press Enter to confirm or
Escape to cancel.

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
Arctic. Saved searches and the theme are stored in %LOCALAPPDATA%\InSight.

## Building

Use `cargo build --locked -p goz-gui --bin InSight --profile fast-gui` on Windows.
GNU builds require a matching WebView2Loader.dll beside the executable and a
MinGW windres tool. The original Win32 interface remains available as the
goz-gui target (InSight-Classic.exe). The portable builds are unsigned.
