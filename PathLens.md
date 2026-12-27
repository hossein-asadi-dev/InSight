# PathLens for Windows

This Rust desktop client is based on goz. It uses the existing gozd index and protocol.
The development build keeps the original Cargo package and binary names.

## Search

Type a pattern in the search box or select **Add filters** below it. Choose the folder,
file name and extension conditions and select **Apply**. Clear a value to remove it.
Select **Include subfolders** to search the folder and all of its descendants.

| Search | Matches |
| --- | --- |
| `abc*.pdf` | PDF names starting with abc |
| `abc\*.pdf` | PDF files directly inside folders named abc |
| `abc*\*.pdf` | PDF files directly inside folders starting with abc |
| `abc\*\*.pdf` | PDF files one level below abc |
| `abc\**\*.pdf` | PDF files at any depth inside abc |
| `abc\a?.pdf` | Two-character PDF base names starting with a inside abc |

The visual editor handles simple relative patterns. Use the original text editor
for absolute paths, quoted paths, spaces and compound goz expressions.
Choose Carbon, Paper, Arctic or the Windows default in **View → Theme**.

## Running locally

Build both packages with `cargo build --locked -p goz-gui -p goz-daemon`.
The portable folder uses PathLens.exe for the GUI. To try it without installing
a service, run `gozd.exe run --console` from an elevated terminal, then launch
PathLens.exe as your normal account. Stop the console process when finished.
If the goz service is already running, use that instance instead.

The index exposes volume-wide file names, sizes and dates to local users.
The GUI shares the original goz settings and instance handling. Close any running
goz-gui before testing. The portable development build is unsigned.
