# Rust Manga

A fast manga reader for Linux, Windows, macOS and Android, written entirely
in Rust. It is a native program: no browser, web server, Java or Kotlin. It
reimplements the main parts of [Mihon](https://github.com/mihonapp/mihon)
and is being extended in stages; it is not a full port.

![Library, chapter list, page and reader menu, shown with generated sample pages](docs/screenshots.png)

## Features

- Finds existing Mihon storage folders (`local/` and `downloads/<source>/`)
- Chapters as image folders, CBZ/ZIP, CBR/RAR, CB7/7Z, CBT/TAR, EPUB or PDF;
  JPEG, PNG, WebP, AVIF, GIF and BMP pages
- Right-to-left, left-to-right and long strip reading; zoom by
  pinching on the screen or a touchpad, or with Ctrl and the wheel
- Light, dark and black (AMOLED) themes, or as the system; English and
  Ukrainian; smooth changes of screen, which can be turned off
- Reader settings, in the reader's menu and in Settings: crop white or black
  borders, black, grey or white background, space between strip pages, strip
  width, page number, which way taps turn pages (or none), darker pages,
  keeping the screen on, and on Android the volume keys
- Two pages side by side in wide windows, with wide pages and covers alone
- Search by title and source, and categories with a fixed order
- Statistics: time spent reading, streaks, charts, most read titles and awards,
  kept only on the device
- Backups: its own (`.rsmanga`), with everything, and ones for Mihon
  (`.tachibk`); both kinds can be restored. One is made by itself every week
- Search of every added site at once, and moving a title to another site with
  its progress, bookmarks, categories and time spent
- Your own Komga or Kavita server as one more site
- A menu on each page (long press or right click): save it as a picture, share
  it on Android, or make it the title's cover
- Auto-scroll, and incognito reading that leaves no progress, history or
  statistics
- Progress, history and read marks, stored only in the app's private folder;
  chapters, titles or everything can be taken out of the history
- Reads, searches and downloads from online sites. No site comes with the
  app: sites come from lists of sites, which are not part of this project and
  are added by their address. A list can also be an index of extensions for
  Mihon: the app takes the names and addresses from it, runs none of the
  extensions, and shows the sites it can read by itself
- An Updates tab with the new chapters of the library, which the app looks
  for by itself (every 24 hours unless changed in Settings), and can download
  as soon as they are found
- A download queue that survives restarts, with pause and cancel
- Mihon's download menu (next chapter, next 5, 10 or 25, unread, all), deleting
  a chapter after reading it (the last read one, or up to the 5th before it;
  bookmarked chapters stay) and downloading 2, 3, 5 or 10 chapters ahead while
  reading, set in Settings, "Downloads"
- A menu on each chapter (long press or right click): read or unread, mark
  the ones before as read, bookmark, download or delete; the chapter list can
  show only unread, downloaded or bookmarked chapters, oldest or newest first
- Looks like Mihon: its dark Material 3 colours and icons, a cover grid with
  unread and download counts, category tabs, a manga page with the cover
  blurred behind it, and tabs at the side on wide windows. All drawn by the
  app itself, with 10 KB of icons
- Opens your manga files for reading only. The app writes only to its own
  folders, and only deletes its own downloads

Not supported: running Mihon extensions, sites on other engines, trackers,
MOBI and DjVu files, and archives with a password or split into parts. Of an
EPUB, only the images are shown.

## Folder layout

On a computer, choose any folder in the app, drop one into the window, or
pass it on the command line. It can be a Mihon folder, a folder of titles, or a
single title:

    <folder>/<title>/<chapter folder or .cbz, .cbr, ...>

On Android, the app finds an existing Mihon folder, or one named `RustManga`:

    RustManga/local/<title>/<chapter folder or .cbz, .cbr, ...>

Android 11 or newer on arm64 is required. The app asks for "All files access",
because Android offers no read-only permission that covers CBZ files.

## Online titles

Browse lists the sites that are added; "Add sites" shows all the sites of the
lists added, by language, with a button to add or remove each. Both have a
field to find a site, and a filter by language at the top right. A title opened there can be read at once, added to the
library, or downloaded by chapter (the arrow in a circle) or several at once
(the download button: next chapter, next 5, 10 or 25, unread or all). Tapping a chapter that is loading stops it; tapping the
check mark twice deletes the file. A site opens with its popular titles; "New"
shows the latest ones.

"Search all sites" in Browse asks every added site, or those of the languages
picked in the filter. A tap on a site's name shows all it has found. "Move" on
the page of a title in the library looks for it the same way; "Move here" on the
page of the one found takes over what was read. Chapters are told by their
numbers: all up to the last read one count as read, unless that number was
unread. Downloads of the old site stay as a title of their own.

The app looks for new chapters of the library's online titles when it starts
and while it runs, every 24 hours by default (Settings, Library, "Look for new chapters":
off, 6, 12, 24 or 48 hours, or once a week); Refresh in Updates or More does it
at once, and opening a title does it every three hours at most. What it finds
is listed in Updates, newest first, with the number of unread ones on the tab.
Settings, Downloads, "Download new chapters" downloads them straight away.

Chapters that Mihon has downloaded are recognised, shown as "On device" and
read from there. The app's own downloads are CBZ files laid out and named like
Mihon's:

    <app folder>/downloads/<site>/<title>/<translators>_<chapter>_<hash>.cbz

The app folder is `RustManga` in the phone's storage, `~/.local/share/rustmanga`
on Linux, `%LOCALAPPDATA%\rustmanga` on Windows and
`~/Library/Application Support/rustmanga` on macOS. Downloads that are waiting
when the app closes go on the next time; More, "Download queue" shows them,
with a button to pause and go on, and one to cancel all.

The internet is only used for these sites, when you browse, read, refresh or
open online titles and for their covers. Requests carry the app's name and
version, no cookies and nothing about you. Sites change and may stop working;
`cargo run --release --example check_sources -- <list>` tells which sites of a
list still do (the list by its address or as a file). Some
list no chapters for titles that have an official publisher.

## Lists of sites

Below the sites, "Add a list" takes the address of a list of sites, such as a
file on GitHub. The app reads it, shows its sites with the others and fetches it
again on Refresh. No list comes with the app. The address can be pasted: a
long press on the field, or its paste button.

The address may be that of an index of extensions for Mihon (`index.pb`,
`index.min.json` or `repo.json`). The extensions are not installed or run. The
app looks up in their source code what each site is made with, and lists the
sites that one of its own engines can read; the first time takes a while.
Sites marked as being for adults are left out unless Settings, "Browse",
"Sites for adults (18+)" is on.

A list can also be a JSON file like this:

    {"sites": [
      {"name": "Some Site", "lang": "en", "url": "https://site.example", "engine": "madara"},
      {"name": "Other Site", "lang": "en", "url": "https://other.example",
       "engine": "mangathemesia", "path": "comics"}
    ]}

`engine` is `madara`, `mangathemesia`, `iken`, `keyoapp` (its second
version, with addresses like `/title-name` instead of `/series/…`), `grouple`
(ReadManga and its sister sites), `zeistmanga` (blogs on Blogger), `yiimanga`,
`zinmangaart`, `uzaymanga` or `pizzareader`; `path` is
the folder that Madara and MangaThemesia sites keep their titles in, `manga`
when left out, and for `zeistmanga` the label of its chapters, `Chapter` when
left out. A few engines read one site each; for those, `urls` gives the
site's other addresses (such as `{"api": "https://api.site.example"}`), and
`pause` the seconds to wait between requests if the site asks for more than
usual. `lang` is a language code, as Mihon gives
it, and `name` should be the one Mihon uses, so that backups find the site;
`id` is the number of its Mihon extension, needed only where it does not follow
from the name.
No code from a list is ever run. Sites behind Cloudflare's check cannot be read.

## Your own server

Below the sites, "Add a server" takes the address of a Komga or Kavita server,
such as `http://192.168.1.10:25600`, and then a key, made on the server in the
settings of your account. For an older Komga, `name:password` does as well. The
server is then a site like the others: its titles can be searched, read, added to
the library and downloaded. The key is kept in a file of its own in the app's
private folder, is sent only to that server and is not part of backups. What is
read here is not reported to the server. A server with a certificate it has signed
itself cannot be reached.

## Backups

More, Settings, Data and storage, "Create backup" makes one of two kinds:

- `.rsmanga`, the app's own: online titles, progress, bookmarks, categories,
  reading modes, lists of sites and all settings. It is gzipped JSON
- `.tachibk`, for Mihon: titles, chapters, progress, bookmarks, history,
  categories and reading modes. Online titles need the site's extension in
  Mihon, local ones the same folders in Mihon's `local`. Downloads of sites the
  app does not know are left out, and it says how many

On Android they go to `RustManga/backups` in the phone's storage; on a computer
the app asks where. The files of the manga themselves are not in a backup.
Neither are the manga folder and the download queue, which belong to a device.

Once a week the app also makes an `.rsmanga` by itself, named
`RustManga_auto_<date>`, in the folder `backups` of the app folder, and keeps the
last four. Settings, Data and storage, "Automatic backups" makes that daily,
monthly or never.

"Restore backup" takes both kinds. Backups in `RustManga/backups`, the manga
folder and in Downloads are listed; on a computer, any file can be chosen or
dropped into the window. Backups made by Suwayomi and Aniyomi also work.

Restoring only adds: chapters already read stay read, and the later page wins.
It can be repeated at any time. Only the settings of an `.rsmanga` replace those
here. Local titles are found again even if the manga folder is elsewhere now.

For backups of Mihon, chapters are matched by the address hash in the
names of Mihon's downloads, then by name, then by number. Titles from the sites
the app knows are added with their chapter lists and progress, and their sites
are added to Browse; of other sources, only chapters whose files are in the
library get progress. To see what an import would do:

    cargo run --release --example check_backup -- <library folder> <backup>

## Controls on a computer

On a Mac, Cmd works wherever Ctrl is written.

| Input | Action |
|---|---|
| Arrows, Space, Page Up/Down, mouse wheel | Turn pages or scroll |
| Home, End | First or last page |
| Ctrl + wheel | Zoom |
| M or a click in the middle | Menu |
| V | Reading mode |
| D | Two pages with the cover alone, two pages, or one page |
| Ctrl + F or / | Search; Enter opens the first result |
| F11 or F | Full screen |
| Esc, Backspace or the mouse's back button | Back |
| Right click on a chapter | Mark as read or unread |
| Ctrl + V | Paste into a text field |

## Building for Linux and Windows

    cargo build --release

The program is `target/release/rustmanga` (`rustmanga.exe` on Windows). It needs
no installation. On Linux, the folder dialog uses the XDG desktop portal.

### Windows

The release has an installer, `RustManga-<version>-windows-x64-setup.exe`, and a
portable `.zip` that needs no installation. The installer asks where to put
shortcuts, needs no administrator, and is removed like any other app; progress
and settings stay in `%LOCALAPPDATA%\rustmanga`. Neither is signed, so Windows
may warn at the first start: "More info", "Run anyway". Each updates itself the
way it came. `windows/setup.ps1` makes the installer with Inno Setup and tries it.

### Debian, Ubuntu, Linux Mint

The release has a package, `RustManga-<version>-linux-amd64.deb`. Open it with
the software centre, or install it in a terminal:

    sudo apt install ./RustManga-*-linux-amd64.deb

`sudo apt remove rustmanga` takes it away again; progress and settings stay in
`~/.local/share/rustmanga`. To make the package from a built program:

    tools/deb.sh target/release/rustmanga RustManga.deb

### Fedora, openSUSE

The package is `RustManga-<version>-linux-x86_64.rpm`. On Fedora:

    sudo dnf install ./RustManga-*-linux-x86_64.rpm

On openSUSE (the package is not signed, hence the option):

    sudo zypper install --allow-unsigned-rpm ./RustManga-*-linux-x86_64.rpm

`sudo dnf remove rustmanga` or `sudo zypper remove rustmanga` takes it away.
`tools/rpm.sh` makes it from a built program, as `tools/deb.sh` does.

## macOS

The release has `RustManga.app` for Macs with Apple chips (M1 and later),
macOS 11 or newer. It is not signed by Apple, so macOS refuses to open it at
first, saying it cannot be opened, cannot be verified or is damaged. Move it to
Applications and run once in Terminal:

    xattr -cr /Applications/RustManga.app

To build it, `tools/macapp.sh` cross-compiles with
[cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild); set `SDKROOT` to
a macOS SDK. On a Mac, `cargo build --release` builds the program alone.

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
