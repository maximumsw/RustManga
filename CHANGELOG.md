# Changes

## 0.15.0

- An index of extensions for Mihon can be added as a list of sites. The app
  shows the sites from it that it can read by itself, and runs no extensions
- Your own Komga or Kavita server: Browse, "Add sites", "Add a server"
- A long press or a right click on a page saves it as a picture, shares it on
  Android, or makes it the title's cover
- Chapters, titles or everything can be removed from the history. What was
  read stays marked as read and in the numbers of Statistics, but a title no
  longer in the history is not among the most read ones either
- PDF files as chapters, and images in AVIF
- Android: the phone's own keyboard is used for typing
- Many more sites can be read, among them those made with MangaBox, Guya,
  FoolSlide and MMRCMS
- Sites for adults (18+) are hidden until turned on in Settings, Browse

## 0.14.0

- "Search all sites" in Browse looks for a title on every added site at once
- "Move" on a title's page takes it to another site with its progress,
  bookmarks, categories, reading mode and time spent
- Sites open with "Popular" or "New" titles, as you choose
- Many more sites can be in lists: those made with ZeistManga, Yiimanga,
  ZinManga, UzayManga and PizzaReader, and the Ukrainian Faust, ComixTopia
  and UAManga (whose chapters are translated by a machine)
- Auto-scroll: the button with a triangle in the reader's menu turns pages or
  moves the strip by itself, at one of nine speeds; a tap stops it
- Incognito, in More: reading leaves no progress, history or statistics
- Backups are made by themselves every week, and the last four are kept.
  Settings, Data and storage, "Automatic backups" changes that
- Windows: an installer, with shortcuts on the desktop and in the Start menu.
  It needs no administrator and updates itself; the portable `.zip` stays

## 0.13.3

- Android: turning pages is smooth on 90 and 120 Hz screens: every frame is
  now drawn in step with the display, pages narrower than the screen are
  enlarged ahead of time, and unpacking the next ones no longer gets in the way
- Zooming with two fingers and going from screen to screen take less work
- Turned pages start and stop gently, go on at the speed of the finger after a
  swipe, and quick taps leave no empty space between pages
- Linux: an `.rpm` package for Fedora, openSUSE and the like, just as the
  `.deb` one

## 0.13.2

- Statistics, in More: time spent reading, chapters and pages, streaks,
  charts of a week, a month and a year, a calendar, hours of the day, most
  read titles, levels and awards. They stay on the device and are part of
  backups; time read in Mihon comes with its backups
- Pinching on a touchpad zooms the page on Linux (Wayland) and Windows too
- Long strips can be zoomed: with a touchpad, two fingers or Ctrl and the
  wheel
- Browse and the page of sites have a field to find a site, and a filter by
  language at the top right
- Every list has a bar at its right that can be dragged
- Linux: a `.deb` package for Debian, Ubuntu, Linux Mint and the like. It
  puts RustManga into the menu of programs with its icon, brings the
  libraries it needs, and is updated from within the app
- Linux: "Restart" after an update starts the new version, not the old one

## 0.13.1

- Backups: Settings, Data and storage, "Create backup" makes the app's own
  `.rsmanga` with everything (online titles, progress, bookmarks, categories,
  sites, settings), or a `.tachibk` for Mihon
- "Restore backup" takes both kinds. It only adds: nothing read here is lost
- Lists can have MangaDex in every language, ReadManga and its sister sites,
  MangaWorld, Komiku, TruyenQQ and DGManga

## 0.13.0

- Settings are a page of their own in More, in sections as in Mihon:
  General, Appearance, Library, Reader, Downloads, Browse, Data and storage,
  About
- Themes: light, dark, black for AMOLED screens, or as the system
- The app speaks Ukrainian: as the system, or as chosen in General
- Screens, menus and switches move smoothly; this can be turned off in
  Appearance
- Touchpads: pages and lists follow the fingers without jerks, a swipe to the
  side turns one page, and pinching zooms
- Messages on a white reader background can be read
- Linux: pasting works on Wayland
- Linux: when libraries for windows are missing, the app says which

## 0.12.1

- New versions are looked for each time the app opens, and when it comes
  back on the screen; a new one is shown in a large window with what
  changed, "Download", "Release on GitHub" and "Later"
- Android: "Download" fetches the new version in the app. A notification
  shows the download, then "Tap to install the update", which opens
  Android's install dialog. The app asks once to show notifications
- macOS: a version for Macs with Apple chips (M1 and later)
- Linux, Windows and macOS: text can be pasted into fields, with Ctrl+V
  (Cmd+V on a Mac) or the paste button
- A list of sites that is not at its address says so, with the address;
  long messages take up to three lines

## 0.12.0

- Library sheet, as in Mihon: the filter button above the library opens
  Filter, Sort and Display
- Filters: downloaded, unread, started, bookmarked, from sites. A tap
  shows only those, a second tap hides them, a third turns the filter off.
  The button lights up while a filter is on
- Sort: alphabetically, last read, latest chapter, unread chapters or total
  chapters; tapping the chosen order turns it round
- Display: compact grid, comfortable grid (titles under covers) or a list;
  covers in a row; badges for unread and downloaded chapters, language and
  local titles; the continue reading button; numbers in category tabs
- Fixed: "Last read" order could be wrong, or close the app, while a search
  or a category was open

## 0.11.0

- Updates of the app: once a day, when the app starts, it looks for a new
  version on GitHub and offers it. More, "App updates" looks at once; "Look
  for app updates" turns the daily look off
- Android: "Update" downloads the new package and opens Android's install
  dialog (Android asks once to allow installs from RustManga)
- Linux and Windows: "Update" downloads the new version and puts it in place
  of the program; "Restart" starts it
- What's new: shown once after an update, and a welcome on the first start.
  More, "About" shows every version's changes
- Android: asks for the display's highest refresh rate, such as 120 Hz

## 0.10.2

- Android: asks for the display's highest refresh rate, such as 120 Hz;
  without it, many phones keep apps at 60 Hz

## 0.10.1

- No site comes with the app any more: all sites, with their addresses, come
  from lists of sites, added by their address in Browse, "Add sites". A new
  start shows no sites. Titles of sites not known yet are kept until a list
  with their site is added
- Paste into text fields: a long press, or the paste button of an empty field
- Lists of sites can give a site's other addresses (`urls`) and a longer
  pause between requests (`pause`)

## 0.10.0

- Mihon's download menu on a site's title: next chapter, next 5, 10 or 25,
  unread, or all
- Delete after reading: off, the last read chapter, or up to the 5th before
  it. Chapters are deleted once the reader has left them; bookmarked chapters
  stay
- Download ahead while reading: 2, 3, 5 or 10 chapters, for titles in the
  library
- A menu on each chapter (long press or right click): mark as read or unread,
  mark the ones before as read, bookmark, download or delete
- Bookmarks, also imported from Mihon backups
- Chapter filter and order: unread, downloaded or bookmarked only; newest or
  oldest first
- More, "Downloads" gathers the download settings

## 0.9.0

- Reader settings: crop borders, background, gap between pages in the strip,
  strip width, page counter, keep the screen on, tap zones, dimming, volume
  keys to turn pages
- Iken and Keyoapp engines; 27 sites in the list that comes with the app

## 0.8.0

- Sites can be added and removed in Browse, "Add sites"
- Madara and MangaThemesia engines, and lists of sites added by address

## 0.7.0

- Updates tab, with new chapters looked for by the app itself
- A download queue that survives restarts, with pause and cancel
- One more site engine

## 0.6.0

- A design after Mihon: Material 3 colours and icons, cover grid, category
  tabs, manga page with a blurred cover, tabs at the side on wide windows

## 0.5.0

- Online sites, with engines for five of them
- Downloads, and online titles from Mihon backups

## 0.4.0

- Two pages side by side on wide windows
- RAR, 7Z, TAR and EPUB chapters

## 0.3.0

- Search, categories, and import from Mihon backups

## 0.2.0

- A native app for Linux and Windows

## 0.1.0

- An offline manga reader for Android
