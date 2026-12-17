# Rust Manga

A fast, offline manga reader for Linux, Windows and Android, written entirely
in Rust. It is a native program: no browser, web server, Java or Kotlin. It
reimplements the local-reading part of [Mihon](https://github.com/mihonapp/mihon)
and is being extended in stages; it is not a full port.

![Library, chapter list, page and reader menu, shown with generated sample pages](docs/screenshots.png)

## Features

- Finds existing Mihon storage folders (`local/` and `downloads/<source>/`)
- Chapters as image folders, CBZ or ZIP; JPEG, PNG, WebP, GIF and BMP pages
- Right-to-left, left-to-right and long strip reading; zoom in the paged modes
- Progress, history and read marks, stored only in the app's private folder
- Opens manga files for reading only, and never uses the internet

Not supported: online sources and Mihon extensions, downloads, trackers,
categories, search, and RAR, 7Z, TAR, EPUB or AVIF files.

## Folder layout

On Linux and Windows, choose any folder in the app, drop one into the window, or
pass it on the command line. It can be a Mihon folder, a folder of titles, or a
single title:

    <folder>/<title>/<chapter folder or .cbz>

On Android, the app finds an existing Mihon folder, or one named `RustManga`:

    RustManga/local/<title>/<chapter folder or .cbz>

Android 11 or newer on arm64 is required. The app asks for "All files access",
because Android offers no read-only permission that covers CBZ files.

## Controls on a computer

| Input | Action |
|---|---|
| Arrows, Space, Page Up/Down, mouse wheel | Turn pages or scroll |
| Home, End | First or last page |
| Ctrl + wheel | Zoom |
| M or a click in the middle | Menu |
| V | Reading mode |
| F11 or F | Full screen |
| Esc, Backspace or the mouse's back button | Back |
| Right click on a chapter | Mark as read or unread |

## Building for Linux and Windows

    cargo build --release

The program is `target/release/rustmanga` (`rustmanga.exe` on Windows). It needs
no installation. On Linux, the folder dialog uses the XDG desktop portal.

## Building for Android

The build was made on a phone, in Ubuntu under Termux (PRoot):

    apt install rustup aapt zipalign apksigner default-jre-headless libandroid-23-java zip python3
    rustup toolchain install stable -t aarch64-linux-android
    ./build.sh

The APK is written to `target/rustmanga.apk`. `.cargo/config.toml` uses Termux's
clang as the linker; on a computer, point `linker` at the Android NDK's
`aarch64-linux-android30-clang` and remove the `-L/system/lib64` argument.

`build.sh` creates `android/debug.keystore` on the first run. It is ignored by
git. Back it up: updates only install over an app signed with the same key.

## Tests

The app logic has no Android dependency, so it also runs on a desktop. Text is
drawn with fonts from `/system/fonts`, and is simply left out without them.

    cargo test
    cargo run --release --example preview -- <output folder>

## License

Apache License 2.0, see [LICENSE](LICENSE) and [NOTICE](NOTICE). Not affiliated
with or endorsed by the Mihon project.
