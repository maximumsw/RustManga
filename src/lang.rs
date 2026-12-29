//! The language of the app: English in the code, Ukrainian from a table.

use std::cell::Cell;
use std::collections::HashMap;
use std::fmt::Display;
use std::sync::OnceLock;

thread_local! {
    // Only the thread that draws needs it; others write English messages,
    // which `message` translates when they are shown.
    static LANGUAGE: Cell<u8> = const { Cell::new(1) };
}

/// 1 English, 2 Ukrainian.
pub fn choose(language: u8) {
    LANGUAGE.set(language);
}

fn ukrainian() -> bool {
    LANGUAGE.get() == 2
}

fn table() -> &'static HashMap<&'static str, &'static str> {
    static TABLE: OnceLock<HashMap<&str, &str>> = OnceLock::new();
    TABLE.get_or_init(|| UKRAINIAN.iter().copied().collect())
}

/// The text in the app's language, or as it is when there is no translation.
pub fn tr(text: &str) -> &str {
    if ukrainian() { table().get(text).copied().unwrap_or(text) } else { text }
}

/// Translates the text, then puts the values in place of each `{}`.
pub fn fill(text: &str, values: &[&dyn Display]) -> String {
    let mut out = String::new();
    let mut parts = tr(text).split("{}");
    out += parts.next().unwrap_or("");
    for (i, part) in parts.enumerate() {
        if let Some(v) = values.get(i) {
            out += &v.to_string();
        }
        out += part;
    }
    out
}

/// Translates a message made elsewhere, which may end with details.
pub fn message(text: &str) -> String {
    if !ukrainian() || table().contains_key(text) {
        return tr(text).to_string();
    }
    if let Some((start, rest)) = text.split_once(": ") {
        if let Some(t) = table().get(format!("{start}: {{}}").as_str()) {
            return t.replace("{}", rest);
        }
    }
    if let Some((start, last)) = text.rsplit_once(' ') {
        if let Some(t) = table().get(format!("{start} {{}}").as_str()) {
            return t.replace("{}", last);
        }
    }
    text.to_string()
}

/// Things that are counted: English for one and more, then Ukrainian for 1, 2 and 5.
pub struct Noun([&'static str; 5]);

pub const CHAPTERS: Noun = Noun(["chapter", "chapters", "розділ", "розділи", "розділів"]);
pub const TITLES: Noun = Noun(["title", "titles", "тайтл", "тайтли", "тайтлів"]);
pub const SITES: Noun = Noun(["site", "sites", "сайт", "сайти", "сайтів"]);
pub const PAGES: Noun = Noun(["page", "pages", "сторінка", "сторінки", "сторінок"]);
pub const DAYS: Noun = Noun(["day", "days", "день", "дні", "днів"]);
/// In the genitive, as after "of".
pub const OF_PAGES: Noun = Noun(["page", "pages", "сторінки", "сторінок", "сторінок"]);
pub const OF_CHAPTERS: Noun = Noun(["chapter", "chapters", "розділу", "розділів", "розділів"]);
pub const OF_TITLES: Noun = Noun(["title", "titles", "тайтлу", "тайтлів", "тайтлів"]);

pub const OF_SITES: Noun = Noun(["site", "sites", "сайту", "сайтів", "сайтів"]);

pub fn count(n: usize, noun: Noun) -> String {
    let word = if !ukrainian() {
        noun.0[usize::from(n != 1)]
    } else {
        match (n % 10, n % 100) {
            (_, 11..=14) => noun.0[4],
            (1, _) => noun.0[2],
            (2..=4, _) => noun.0[3],
            _ => noun.0[4],
        }
    };
    format!("{n} {word}")
}

const UKRAINIAN: &[(&str, &str)] = &[
    ("Statistics", "Статистика"),
    ("Time, streaks, charts and awards", "Час, серії, графіки й нагороди"),
    ("Jan", "січ"),
    ("Feb", "лют"),
    ("Mar", "бер"),
    ("Apr", "кві"),
    ("May", "тра"),
    ("Jun", "чер"),
    ("Jul", "лип"),
    ("Aug", "сер"),
    ("Sep", "вер"),
    ("Oct", "жов"),
    ("Nov", "лис"),
    ("Dec", "гру"),
    ("Mon", "Пн"),
    ("Tue", "Вт"),
    ("Wed", "Ср"),
    ("Thu", "Чт"),
    ("Fri", "Пт"),
    ("Sat", "Сб"),
    ("Sun", "Нд"),
    ("{} s", "{} с"),
    ("{} min", "{} хв"),
    ("{} h", "{} год"),
    ("{} h {} min", "{} год {} хв"),
    ("{} {} {}", "{} {} {}"),
    ("Newcomer", "Новачок"),
    ("Avid reader", "Читач"),
    ("Bookworm", "Книжковий хробак"),
    ("Connoisseur", "Знавець"),
    ("Otaku", "Отаку"),
    ("Sensei", "Сенсей"),
    ("Legend", "Легенда"),
    ("First page", "Перша сторінка"),
    ("Read a chapter", "Прочитати розділ"),
    ("A hundred", "Сотня"),
    ("Read 100 chapters", "Прочитати 100 розділів"),
    ("A thousand", "Тисяча"),
    ("Read 1000 chapters", "Прочитати 1000 розділів"),
    ("Warmed up", "Розігрів"),
    ("Read for 10 hours", "Читати 10 годин"),
    ("Hundred hours", "Сто годин"),
    ("Read for 100 hours", "Читати 100 годин"),
    ("On fire", "У вогні"),
    ("Read 7 days in a row", "Читати 7 днів поспіль"),
    ("Unstoppable", "Без упину"),
    ("Read 30 days in a row", "Читати 30 днів поспіль"),
    ("Marathon", "Марафон"),
    ("Read 20 chapters in a day", "20 розділів за день"),
    ("Night owl", "Нічна сова"),
    ("Read 300 pages after midnight", "300 сторінок після півночі"),
    ("Early bird", "Рання пташка"),
    ("Read 300 pages before 9", "300 сторінок до 9 ранку"),
    ("To the end", "До кінця"),
    ("Finish a title", "Дочитати тайтл"),
    ("Collector", "Колекціонер"),
    ("Keep 25 titles in the library", "25 тайтлів у бібліотеці"),
    ("Nothing here yet.", "Тут поки порожньо."),
    ("Read a chapter, and your numbers", "Прочитайте розділ, і ваші числа"),
    ("start to grow.", "почнуть рости."),
    ("Did you know?", "А ви знали?"),
    ("level", "рівень"),
    ("Time spent reading", "Час за читанням"),
    ("and about {} before it was counted", "і ще приблизно {} до початку обліку"),
    ("Counted from now on", "Відлік починається зараз"),
    ("{} on a day of reading", "{} за день читання"),
    ("{} to level {}", "{} до рівня {}"),
    ("Read today to start one", "Почитайте сьогодні, щоб почати серію"),
    ("in a row, keep going!", "поспіль, так тримати!"),
    ("the longest streak", "найдовша серія"),
    ("chapters read, {} today", "розділів прочитано, сьогодні {}"),
    ("pages read, {} today", "сторінок прочитано, сьогодні {}"),
    ("Week", "Тиждень"),
    ("Month", "Місяць"),
    ("Year", "Рік"),
    ("much more", "значно більше"),
    ("than the time before", "проти минулого періоду"),
    ("{} with reading in a year", "{} із читанням за рік"),
    ("Time of day", "Час доби"),
    ("You are a night owl", "Ви нічна сова"),
    ("You are an early bird", "Ви рання пташка"),
    ("You read by daylight", "Ви читаєте вдень"),
    ("Evenings are for manga", "Вечори — для манґи"),
    ("most at {}:00", "найбільше о {}:00"),
    ("Most read titles", "Найбільше прочитані"),
    ("Your library", "Ваша бібліотека"),
    ("read", "прочитано"),
    ("In progress", "У процесі"),
    ("Chapters read", "Прочитано розділів"),
    ("Chapters on this device", "Розділів на пристрої"),
    ("Everest", "Еверест"),
    ("Hoverla", "Говерла"),
    ("the Eiffel Tower", "Ейфелева вежа"),
    ("the Statue of Liberty", "Статуя Свободи"),
    ("{} km", "{} км"),
    ("{} m", "{} м"),
    ("Your pages end to end make {}: {} times {}", "Ваші сторінки, складені в лінію, — це {}: {} × {}"),
    ("In the time you read, {} films of two hours fit", "За час вашого читання можна було б подивитися двогодинних фільмів: {}"),
    ("Your biggest day was {}: {}", "Ваш найпродуктивніший день — {}: {}"),
    ("You read longest on {}: {}", "Найдовше ви читали {}: {}"),
    ("Mondays", "понеділках"),
    ("Tuesdays", "вівторках"),
    ("Wednesdays", "середах"),
    ("Thursdays", "четвергах"),
    ("Fridays", "п'ятницях"),
    ("Saturdays", "суботах"),
    ("Sundays", "неділях"),
    ("You read most on {}: {}% of all pages", "Найбільше ви читаєте по {}: {}% усіх сторінок"),
    ("A page takes you {} seconds", "Одна сторінка займає у вас {} с"),
    ("The rest of your library is {} of reading", "Решта вашої бібліотеки — це {} читання"),
    ("After {} this gets interesting", "Після {} тут стане цікавіше"),
    ("Awards: {} of {}", "Нагороди: {} з {}"),
    // Tabs, settings
    ("Library", "Бібліотека"),
    ("Updates", "Оновлення"),
    ("History", "Історія"),
    ("Browse", "Огляд"),
    ("Find a site", "Знайти сайт"),
    ("All languages", "Усі мови"),
    ("None of the added sites match.", "Серед доданих сайтів такого немає."),
    ("No such site in your lists.", "У ваших списках такого сайту немає."),
    ("Found in your lists, not added yet: {}", "Знайдено у ваших списках, ще не додано: {}"),
    ("More", "Ще"),
    ("Settings", "Налаштування"),
    ("Theme, language, reader, downloads and more", "Тема, мова, читалка, завантаження та інше"),
    ("General", "Загальні"),
    ("Language, app updates", "Мова, оновлення застосунку"),
    ("Appearance", "Вигляд"),
    ("Theme, animations", "Тема, анімації"),
    ("Folder, categories, new chapters", "Папка, категорії, нові розділи"),
    ("Reader", "Читалка"),
    ("Reading mode, background, taps, brightness", "Режим читання, тло, дотики, яскравість"),
    ("Downloads", "Завантаження"),
    ("Automatic download, deleting after reading", "Автозавантаження, видалення прочитаного"),
    ("Sites and lists of sites", "Сайти та списки сайтів"),
    ("Data and storage", "Дані та сховище"),
    ("Create and restore backups", "Створення й відновлення резервних копій"),
    ("Create backup", "Створити резервну копію"),
    ("With everything (.rsmanga), or for Mihon (.tachibk)", "З усім (.rsmanga) або для Mihon (.tachibk)"),
    ("Restore backup", "Відновити з копії"),
    ("From RustManga or Mihon. Nothing here is lost.", "З RustManga чи Mihon. Нічого звідси не зникне."),
    ("RustManga (.rsmanga): everything", "RustManga (.rsmanga): усе"),
    ("For Mihon (.tachibk)", "Для Mihon (.tachibk)"),
    ("No backup was made", "Резервну копію не створено"),
    ("Backup", "Резервна копія"),
    ("Backup created", "Резервну копію створено"),
    ("Folder", "Папка"),
    ("Titles", "Тайтли"),
    ("Online titles", "Онлайн-тайтли"),
    ("With reading progress", "З прогресом читання"),
    ("Left out: {}", "Не ввійшло: {}"),
    ("Downloads of sites that are not known here, or of titles not in the library", "Завантаження з невідомих тут сайтів або тайтлів поза бібліотекою"),
    ("Backup restored", "Резервну копію відновлено"),
    ("New bookmarks", "Нові закладки"),
    ("As in the backup", "Як у резервній копії"),
    ("Save the backup", "Збереження резервної копії"),
    ("This is not a backup of RustManga or Mihon", "Це не резервна копія RustManga чи Mihon"),
    ("The backup is from a newer version of RustManga", "Резервна копія з новішої версії RustManga"),
    ("About", "Про застосунок"),
    ("Version, changes, licence", "Версія, зміни, ліцензія"),
    ("As the system", "Як у системі"),
    ("Light", "Світла"),
    ("Dark", "Темна"),
    ("Black (AMOLED)", "Чорна (AMOLED)"),
    ("Theme", "Тема"),
    ("Animations", "Анімації"),
    ("Screens and switches move smoothly", "Плавні переходи екранів і перемикачів"),
    ("Language", "Мова"),
    ("Look for app updates", "Перевіряти оновлення застосунку"),
    ("Each time the app opens", "Щоразу під час запуску"),
    ("App updates", "Оновлення застосунку"),
    ("Arrows or Space", "Стрілки або пробіл"),
    ("Turn pages", "Гортати сторінки"),
    ("M, V, D", "M, V, D"),
    ("Menu, reading mode, two pages", "Меню, режим читання, дві сторінки"),
    ("Ctrl+F, F11, Esc", "Ctrl+F, F11, Esc"),
    ("Search, full screen, back", "Пошук, на весь екран, назад"),
    ("None yet, tap to add", "Ще немає, торкніться, щоб додати"),
    ("Off", "Вимкнено"),
    ("Once a week", "Раз на тиждень"),
    ("Every {} hours", "Кожні {} год"),
    ("None found", "Не знайдено"),
    ("Folders", "Папки"),
    ("Categories", "Категорії"),
    ("Look for new chapters", "Шукати нові розділи"),
    ("Unsupported files", "Непідтримувані файли"),
    ("{} skipped (MOBI, AZW3, DJVU)", "Пропущено: {} (MOBI, AZW3, DJVU)"),
    ("Default reading mode", "Типовий режим читання"),
    ("On wide screens", "На широких екранах"),
    ("Last read chapter", "Останній прочитаний розділ"),
    ("2nd to last read chapter", "Передостанній прочитаний розділ"),
    ("3rd to last read chapter", "3-й з кінця прочитаний розділ"),
    ("{}th to last read chapter", "{}-й з кінця прочитаний розділ"),
    ("Not possible here", "Тут неможливо"),
    ("Download location", "Місце завантажень"),
    ("Download new chapters", "Завантажувати нові розділи"),
    ("Of titles in the library, as they are found", "Для тайтлів з бібліотеки"),
    ("Delete after reading", "Видаляти після читання"),
    ("Download ahead while reading", "Завантажувати наперед під час читання"),
    ("{} of {} added to Browse", "Додано до огляду: {} з {}"),
    ("Version", "Версія"),
    ("What's new", "Що нового"),
    ("Changes in every version", "Зміни в кожній версії"),
    ("RustManga on GitHub", "RustManga на GitHub"),
    ("Releases and source code", "Випуски та вихідний код"),
    ("Based on Mihon", "На основі Mihon"),
    ("Apache 2.0 licence. Not affiliated.", "Ліцензія Apache 2.0. Не пов'язано з авторами Mihon."),
    // Reader
    ("Right to left", "Справа наліво"),
    ("Left to right", "Зліва направо"),
    ("Long strip", "Довга стрічка"),
    ("Two pages, cover alone", "Дві сторінки, обкладинка окремо"),
    ("Two pages", "Дві сторінки"),
    ("One page", "Одна сторінка"),
    ("Black", "Чорне"),
    ("Grey", "Сіре"),
    ("White", "Біле"),
    ("Whole window", "Усе вікно"),
    ("Left and right side", "Лівий і правий бік"),
    ("The other way round", "Навпаки"),
    ("Only show the menu", "Лише показують меню"),
    ("Crop borders", "Обрізати поля"),
    ("Background", "Тло"),
    ("Space between strip pages", "Проміжки у стрічці"),
    ("Width of the strip", "Ширина стрічки"),
    ("Page number", "Номер сторінки"),
    ("Tapping turns pages", "Дотики гортають сторінки"),
    ("Darken pages", "Затемнення сторінок"),
    ("Keep the screen on", "Не вимикати екран"),
    ("Volume keys turn pages", "Гортати кнопками гучності"),
    ("Finished", "Прочитано"),
    ("Next", "Далі"),
    ("Next chapter", "Наступний розділ"),
    ("There is no next chapter", "Наступного розділу немає"),
    ("This is the last chapter", "Це останній розділ"),
    ("This is the first chapter", "Це перший розділ"),
    ("The window is too narrow for two pages", "Вікно завузьке для двох сторінок"),
    ("Page {}: {}", "Сторінка {}: {}"),
    ("Loading…", "Завантаження…"),
    ("Loading chapter…", "Завантаження розділу…"),
    // App updates
    ("Looking for a new version…", "Пошук нової версії…"),
    ("Downloading…", "Завантаження…"),
    ("Version {} is downloaded", "Версію {} завантажено"),
    ("Version {} is out, tap to update", "Вийшла версія {}, торкніться, щоб оновити"),
    ("Tap to look for a new version", "Торкніться, щоб перевірити нову версію"),
    ("Version {} is out: see More", "Вийшла версія {}: дивіться «Ще»"),
    ("You have the newest version", "У вас найновіша версія"),
    ("A new version is out", "Вийшла нова версія"),
    ("RustManga {} · you have {}", "RustManga {} · у вас {}"),
    ("Install", "Встановити"),
    ("Restart", "Перезапустити"),
    ("Try again", "Спробувати ще раз"),
    ("Download", "Завантажити"),
    ("There is no download for this system: get it from GitHub.", "Для цієї системи завантаження немає: візьміть його на GitHub."),
    ("Downloading the new version…", "Нова версія завантажується…"),
    ("Downloaded. Tap the notification, or Install.", "Завантажено. Торкніться сповіщення або «Встановити»."),
    ("The installation was not allowed", "Встановлення не дозволено"),
    ("The package could not be installed", "Не вдалося встановити пакунок"),
    ("Get the package from GitHub to update", "Щоб оновити, завантажте пакунок з GitHub"),
    ("Downloaded.", "Завантажено."),
    ("Installed. Restart to use the new version.", "Встановлено. Перезапустіть, щоб користуватися новою версією."),
    ("The download failed: {}", "Не вдалося завантажити: {}"),
    ("See the release on GitHub for what changed.", "Що змінилося, дивіться у випуску на GitHub."),
    ("Release on GitHub", "Випуск на GitHub"),
    ("Later", "Пізніше"),
    ("Version {}", "Версія {}"),
    ("Got it", "Зрозуміло"),
    ("Welcome to RustManga", "Вітаємо в RustManga"),
    ("What's new in {}", "Що нового в {}"),
    ("Changes", "Зміни"),
    ("A fast manga reader for your own files and for online sites.", "Швидка читалка манґи для ваших файлів і для онлайн-сайтів."),
    ("Your manga folder is only read, never changed. Online sites come from lists of sites: add one in Browse, \"Add sites\".", "Папка з манґою лише читається й ніколи не змінюється. Онлайн-сайти беруться зі списків сайтів: додайте список в «Огляді», «Додати сайти»."),
    // Titles and chapters
    ("Cannot open: {}", "Не вдалося відкрити: {}"),
    ("Paste", "Вставити"),
    ("Next 5 chapters", "Наступні 5 розділів"),
    ("Next 10 chapters", "Наступні 10 розділів"),
    ("Next 25 chapters", "Наступні 25 розділів"),
    ("Unread", "Непрочитані"),
    ("All", "Усі"),
    ("Mark as unread", "Позначити непрочитаним"),
    ("Mark as read", "Позначити прочитаним"),
    ("Remove bookmark", "Прибрати закладку"),
    ("Bookmark", "Додати закладку"),
    ("Mark previous as read", "Позначити попередні прочитаними"),
    ("Delete download", "Видалити завантажене"),
    ("Bookmark removed", "Закладку прибрано"),
    ("Previous chapters marked as read", "Попередні розділи позначено прочитаними"),
    ("Download deleted", "Завантажене видалено"),
    ("Unread only", "Лише непрочитані"),
    ("Downloaded only", "Лише завантажені"),
    ("Bookmarked only", "Лише із закладками"),
    ("Oldest first", "Спершу найстаріші"),
    ("Download stopped", "Завантаження зупинено"),
    ("Looking for new sites…", "Пошук нових сайтів…"),
    ("Marked as unread", "Позначено непрочитаним"),
    ("Marked as read", "Позначено прочитаним"),
    ("No new chapters", "Нових розділів немає"),
    ("New: {}", "Нове: {}"),
    ("{}, {} titles could not be checked", "{}. Не вдалося перевірити тайтлів: {}"),
    ("Removed from the library", "Прибрано з бібліотеки"),
    ("Added to the library", "Додано до бібліотеки"),
    ("Cannot delete: {}", "Не вдалося видалити: {}"),
    ("Nothing to download", "Нема чого завантажувати"),
    ("Queued: {}", "У черзі: {}"),
    ("Not downloaded: {}", "Не завантажено: {}"),
    ("{}  ·  {} unread", "{}  ·  непрочитаних: {}"),
    ("In library", "У бібліотеці"),
    ("Add to library", "До бібліотеки"),
    ("Looking for chapters…", "Пошук розділів…"),
    ("{} of {}", "{} з {}"),
    ("Checking for new chapters…", "Перевірка нових розділів…"),
    ("No chapters", "Розділів немає"),
    ("Page {}", "Сторінка {}"),
    ("Page {} of {}", "Сторінка {} з {}"),
    ("Read again", "Читати знову"),
    ("Resume", "Продовжити"),
    ("Start", "Почати"),
    // Import
    ("Wait until the library is ready", "Зачекайте, поки бібліотека буде готова"),
    ("Nothing was imported", "Нічого не імпортовано"),
    ("File", "Файл"),
    ("Import finished", "Імпорт завершено"),
    ("Titles found in both", "Тайтли, знайдені в обох"),
    ("{} of {} here", "{} з {} тут"),
    ("Newly marked as read", "Щойно позначено прочитаними"),
    ("Continue from the saved page", "Продовжаться зі збереженої сторінки"),
    ("New categories", "Нові категорії"),
    ("Read in Mihon, but not found here", "Прочитано в Mihon, але тут не знайдено"),
    ("Online titles added", "Додано онлайн-тайтлів"),
    ("Sources this app does not know", "Джерела, яких застосунок не знає"),
    ("A .rsmanga file, or a .tachibk from Mihon, Suwayomi or Aniyomi", "Файл .rsmanga або .tachibk з Mihon, Suwayomi чи Aniyomi"),
    ("Choose a file…", "Вибрати файл…"),
    ("No backups found in your manga", "Не знайдено резервних копій у папці"),
    ("folder or in Downloads.", "з манґою чи в «Завантаженнях»."),
    ("Make one here with Create backup, or in Mihon:", "Створіть її тут або в Mihon:"),
    ("More, Data and storage, Create backup.", "Ще, Дані та сховище, Створити резервну копію."),
    // A page
    ("Save the page", "Зберегти сторінку"),
    ("Share the page", "Поділитися сторінкою"),
    ("Set as cover", "Зробити обкладинкою"),
    ("Bring back the old cover", "Повернути стару обкладинку"),
    ("The old cover is back", "Стару обкладинку повернуто"),
    ("This is the cover now", "Тепер це обкладинка"),
    ("The page was not saved", "Сторінку не збережено"),
    ("Saved to {}", "Збережено в {}"),
    ("Nowhere to save the page", "Немає куди зберегти сторінку"),
    ("Cannot share the page", "Не вдалося поділитися сторінкою"),
    // Lists of sites
    ("Type the address of a list of sites", "Введіть адресу списку сайтів"),
    ("This list is already added", "Цей список уже додано"),
    ("In the list: {}", "У списку: {}"),
    ("Reading: {} of {}", "Читаю: {} з {}"),
    ("Sites for adults (18+)", "Сайти для дорослих (18+)"),
    ("Listed with the others", "Показувати разом з іншими"),
    ("This list has no sites that this app can read", "У цьому списку немає сайтів, які вміє читати додаток"),
    ("This list is for a server of your own: use “Add a server”", "Цей список для власного сервера: натисніть «Додати сервер»"),
    ("There is no list at {}", "За адресою {} списку немає"),
    ("Address of a list of sites", "Адреса списку сайтів"),
    ("A list of sites, or an index of extensions", "Список сайтів або перелік розширень"),
    ("for Mihon. The sites in it are read by this", "для Mihon. Сайти з нього читає сам"),
    ("app itself: no code is downloaded.", "застосунок: код не завантажується."),
    ("Add", "Додати"),
    ("Remove", "Прибрати"),
    ("Lists of sites", "Списки сайтів"),
    ("No sites come with the app. Add a list of", "Застосунок не має власних сайтів. Додайте"),
    ("sites by its address; its sites appear here.", "список за адресою, і його сайти з'являться тут."),
    ("from {}", "з {}"),
    ("{} site, from {}", "сайт {}, з {}"),
    ("Add a list", "Додати список"),
    ("By its address", "За адресою"),
    ("Add a server", "Додати сервер"),
    ("Your own Komga or Kavita", "Ваш власний Komga чи Kavita"),
    ("Your own Komga or Kavita, for example", "Ваш власний Komga чи Kavita, наприклад"),
    ("Your servers", "Ваші сервери"),
    ("Address of the server", "Адреса сервера"),
    ("Type the address of your server", "Введіть адресу свого сервера"),
    ("Key", "Ключ"),
    ("Type the key first", "Спершу введіть ключ"),
    ("Make a key in the settings of your account", "Створіть ключ у налаштуваннях свого"),
    ("on the server. For an older Komga, type", "облікового запису на сервері. Для старішого"),
    ("your e-mail and password as name:password", "Komga введіть пошту і пароль: пошта:пароль"),
    ("Asking the server…", "Питаю сервер…"),
    ("The server is added", "Сервер додано"),
    ("The server does not accept this key", "Сервер не приймає цей ключ"),
    ("There is no Komga or Kavita at this address", "За цією адресою немає ні Komga, ні Kavita"),
    ("Sites", "Сайти"),
    ("Add a list of sites first", "Спершу додайте список сайтів"),
    ("To choose from: {}, or more lists", "На вибір: {}, або інші списки"),
    ("Add sites", "Додати сайти"),
    // Categories
    ("Type a name first", "Спершу введіть назву"),
    ("This category already exists", "Така категорія вже є"),
    ("New category", "Нова категорія"),
    ("Set categories", "Вибрати категорії"),
    ("Edit categories", "Змінити категорії"),
    ("Category name", "Назва категорії"),
    ("Save", "Зберегти"),
    ("Delete?", "Видалити?"),
    // Library
    ("Access to your manga", "Доступ до вашої манґи"),
    ("To read CBZ files, Android requires", "Щоб читати файли CBZ, Android вимагає"),
    ("the \"All files access\" permission.", "дозволу «Доступ до всіх файлів»."),
    ("Your files are only read, never changed.", "Ваші файли лише читаються, не змінюються."),
    ("Open settings", "Відкрити налаштування"),
    ("Looking for manga…", "Пошук манґи…"),
    ("No manga found in this folder.", "У цій папці манґи не знайдено."),
    ("Where is your manga?", "Де ваша манґа?"),
    ("Pick a folder with titles, or a Mihon folder,", "Виберіть папку з тайтлами або папку Mihon,"),
    ("or find something online in Browse.", "або знайдіть щось онлайн в «Огляді»."),
    ("Choose folder", "Вибрати папку"),
    ("Your library is empty. Add some in Browse,", "Бібліотека порожня. Додайте щось в «Огляді»,"),
    ("or put chapters (folders or CBZ) in", "або покладіть розділи (папки чи CBZ) в"),
    ("RustManga/local/<title>/", "RustManga/local/<назва>/"),
    ("or use an existing Mihon folder.", "або користуйтеся наявною папкою Mihon."),
    ("Nothing found.", "Нічого не знайдено."),
    ("No titles pass the filters.", "Жоден тайтл не відповідає фільтрам."),
    ("This category is empty.", "Ця категорія порожня."),
    ("Local", "Локально"),
    ("{} unread of {}", "непрочитаних: {} з {}"),
    ("Search titles and sources", "Пошук тайтлів і джерел"),
    ("Display mode", "Вигляд списку"),
    ("Compact grid", "Компактна сітка"),
    ("Comfortable grid", "Простора сітка"),
    ("List", "Список"),
    ("Auto", "Авто"),
    ("Covers in a row", "Обкладинок у рядку"),
    ("Badges", "Позначки"),
    ("Unread chapters", "Непрочитані розділи"),
    ("Downloaded chapters", "Завантажені розділи"),
    ("Local titles", "Локальні тайтли"),
    ("Other", "Інше"),
    ("Continue reading button", "Кнопка «Продовжити читання»"),
    ("Number of titles in category tabs", "Кількість тайтлів у вкладках категорій"),
    ("Filter", "Фільтр"),
    ("Sort", "Порядок"),
    ("Display", "Вигляд"),
    ("Downloaded", "Завантажені"),
    ("Started", "Розпочаті"),
    ("Bookmarked", "Із закладками"),
    ("From sites", "Із сайтів"),
    ("Alphabetically", "За абеткою"),
    ("Last read", "За останнім читанням"),
    ("Latest chapter", "За останнім розділом"),
    ("Total chapters", "За кількістю розділів"),
    // Updates, history, downloads, More
    ("Looking for new chapters of {}…", "Пошук нових розділів для {}…"),
    ("Not looked for new chapters yet", "Нових розділів ще не шукали"),
    ("Last looked for new chapters: {}", "Нові розділи шукали: {}"),
    ("No recent updates.", "Нещодавніх оновлень немає."),
    ("New chapters of titles in your", "Нові розділи тайтлів із вашої"),
    ("library will show up here.", "бібліотеки з'являться тут."),
    ("No downloads.", "Завантажень немає."),
    ("Paused", "Призупинено"),
    ("Waiting", "Очікує"),
    ("{} of {} pages", "Сторінки: {} з {}"),
    ("Pause", "Призупинити"),
    ("Downloads ({})", "Завантаження ({})"),
    ("The history is empty.", "Історія порожня."),
    ("Clear the whole history", "Очистити всю історію"),
    ("Remove this chapter from the history", "Прибрати цей розділ з історії"),
    ("Remove the whole title from the history", "Прибрати весь тайтл з історії"),
    ("Search {}", "Пошук: {}"),
    ("Scanning…", "Сканування…"),
    ("Asking about {}…", "Перевірка {}…"),
    ("Kept in {}", "Зберігаються в {}"),
    ("{} waiting, paused", "Очікує {}, призупинено"),
    ("{} left", "Залишилося: {}"),
    ("Refresh library", "Оновити бібліотеку"),
    ("Download queue", "Черга завантажень"),
    ("Just now", "Щойно"),
    ("{} min ago", "{} хв тому"),
    ("{} h ago", "{} год тому"),
    ("{} d ago", "{} дн. тому"),
    ("Today", "Сьогодні"),
    ("Yesterday", "Учора"),
    ("{} days ago", "{} дн. тому"),
    ("{} week ago", "{} тиж. тому"),
    ("{} weeks ago", "{} тиж. тому"),
    ("1 month ago", "Місяць тому"),
    ("{} months ago", "{} міс. тому"),
    ("Over a year ago", "Понад рік тому"),
    // Languages of sites
    ("Ukrainian", "Українська"),
    ("English", "Англійська"),
    ("Russian", "Російська"),
    ("Spanish", "Іспанська"),
    ("Portuguese", "Португальська"),
    ("French", "Французька"),
    ("Indonesian", "Індонезійська"),
    ("Italian", "Італійська"),
    ("Polish", "Польська"),
    ("Turkish", "Турецька"),
    ("Hebrew", "Іврит"),
    ("Romanian", "Румунська"),
    ("Georgian", "Грузинська"),
    ("Bulgarian", "Болгарська"),
    ("Belarusian", "Білоруська"),
    ("Hindi", "Гінді"),
    ("Afrikaans", "Африкаанс"),
    ("Albanian", "Албанська"),
    ("Azerbaijani", "Азербайджанська"),
    ("Basque", "Баскська"),
    ("Bengali", "Бенгальська"),
    ("Burmese", "Бірманська"),
    ("Catalan", "Каталонська"),
    ("Chuvash", "Чуваська"),
    ("Croatian", "Хорватська"),
    ("Czech", "Чеська"),
    ("Danish", "Данська"),
    ("Dutch", "Нідерландська"),
    ("Esperanto", "Есперанто"),
    ("Estonian", "Естонська"),
    ("Filipino", "Філіппінська"),
    ("Finnish", "Фінська"),
    ("Greek", "Грецька"),
    ("Hungarian", "Угорська"),
    ("Irish", "Ірландська"),
    ("Javanese", "Яванська"),
    ("Kazakh", "Казахська"),
    ("Latin", "Латинська"),
    ("Lithuanian", "Литовська"),
    ("Malay", "Малайська"),
    ("Mongolian", "Монгольська"),
    ("Nepali", "Непальська"),
    ("Norwegian", "Норвезька"),
    ("Persian", "Перська"),
    ("Serbian", "Сербська"),
    ("Slovak", "Словацька"),
    ("Swedish", "Шведська"),
    ("Tamil", "Тамільська"),
    ("Telugu", "Телугу"),
    ("Urdu", "Урду"),
    ("Uzbek", "Узбецька"),
    ("Arabic", "Арабська"),
    ("German", "Німецька"),
    ("Japanese", "Японська"),
    ("Korean", "Корейська"),
    ("Chinese", "Китайська"),
    ("Vietnamese", "В'єтнамська"),
    ("Thai", "Тайська"),
    // Search of all sites, and moving between them
    ("Search all sites", "Пошук на всіх сайтах"),
    ("One title, everywhere at once", "Один тайтл, усюди одразу"),
    ("Asks every site you have added", "Питає кожен доданий сайт"),
    ("Asked {} of {}…", "Опитано {} з {}…"),
    ("Found on {} of {}", "Знайдено на {} з {}"),
    ("Found on {} of {}, no answer from {}", "Знайдено на {} з {}, не відповіли: {}"),
    ("Choose where to move", "Виберіть, куди перенести"),
    ("Move", "Перенести"),
    ("Move here", "Сюди"),
    ("Moved to {}", "Перенесено: {}"),
    ("Popular", "Популярне"),
    ("New", "Нове"),
    // Reading by itself, and without traces
    ("Auto-scroll speed", "Швидкість автогортання"),
    ("A tap stops it", "Торкніться, щоб зупинити"),
    ("Incognito", "Інкогніто"),
    ("Reading is not written down", "Прочитане не записується"),
    ("Incognito: this reading is not written down", "Інкогніто: це читання не записується"),
    ("Automatic backups", "Автоматичні копії"),
    ("Once a day", "Щодня"),
    ("Once a month", "Щомісяця"),
    ("last one: {}", "остання: {}"),
    // Messages of sites, files and updates
    ("The site no longer has this", "На сайті цього вже немає"),
    ("The site refused the request", "Сайт відхилив запит"),
    ("The site asks to slow down, try later", "Сайт просить зачекати, спробуйте пізніше"),
    ("The site answered with error {}", "Сайт відповів помилкою {}"),
    ("Cancelled", "Скасовано"),
    ("The connection was lost", "З'єднання втрачено"),
    ("The file is too large", "Файл завеликий"),
    ("No internet connection, or the site is gone", "Немає інтернету, або сайт зник"),
    ("The site does not answer", "Сайт не відповідає"),
    ("Cannot connect to the site", "Не вдалося з'єднатися із сайтом"),
    ("Cannot connect: {}", "Не вдалося з'єднатися: {}"),
    ("Nowhere to keep the download", "Нема де зберегти завантаження"),
    ("Damaged data", "Пошкоджені дані"),
    ("The site sent something that is not an image", "Сайт надіслав не зображення"),
    ("There is no folder for downloads", "Немає папки для завантажень"),
    ("Cannot make a folder: {}", "Не вдалося створити папку: {}"),
    ("Cannot save: {}", "Не вдалося зберегти: {}"),
    ("The backup is damaged", "Резервна копія пошкоджена"),
    ("Old JSON backups are not supported", "Старі копії JSON не підтримуються"),
    ("This is not a Mihon backup", "Це не резервна копія Mihon"),
    ("No images in this chapter", "У цьому розділі немає зображень"),
    ("Not downloaded", "Не завантажено"),
    ("Password-protected archive", "Архів захищено паролем"),
    ("Not in the archive", "Немає в архіві"),
    ("The archive is too large to unpack", "Архів завеликий для розпакування"),
    ("Damaged archive", "Пошкоджений архів"),
    ("Unexpected answer from GitHub", "Неочікувана відповідь від GitHub"),
    ("No release found", "Випуску не знайдено"),
    ("The download is damaged", "Завантажене пошкоджено"),
    ("The program is missing from the download", "У завантаженому немає програми"),
    ("Cannot replace the program: {}", "Не вдалося замінити програму: {}"),
    ("This is not a list of sites for this app", "Це не список сайтів для цього застосунку"),
    ("This site needs at least 3 letters", "Цьому сайту потрібно щонайменше 3 літери"),
    ("This site needs at least 2 letters", "Цьому сайту потрібно щонайменше 2 літери"),
    ("The site has changed, cannot read it", "Сайт змінився, не вдається його прочитати"),
    ("The site lists no chapters, perhaps at the publisher's request", "На сайті немає розділів, можливо, на вимогу видавця"),
    ("The site shows no pages here", "Сайт не показує тут сторінок"),
    ("The site shows no page here", "Сайт не показує тут сторінки"),
    ("This site hides its pages in a way this app cannot read yet", "Сайт приховує сторінки так, що застосунок ще не вміє їх читати"),
    ("The site lets only its members read this", "Сайт дозволяє читати це лише учасникам"),
    ("This is a novel, which this app cannot show", "Це роман, а його застосунок показати не може"),
    ("The site wants this chapter paid for", "Сайт хоче плату за цей розділ"),
    ("Empty image", "Порожнє зображення"),
    // Windows and notifications of the system
    ("Nothing to paste", "Нема чого вставити"),
    ("Cannot open the installer", "Не вдалося відкрити встановлювач"),
    ("Downloading RustManga {}", "Завантажується RustManga {}"),
    ("The update is on its way", "Оновлення вже в дорозі"),
    ("RustManga {} is downloaded", "RustManga {} завантажено"),
    ("Tap to install the update", "Торкніться, щоб встановити оновлення"),
    ("The update failed", "Не вдалося оновити"),
    ("Cannot save the downloaded package", "Не вдалося зберегти завантажений пакет"),
    ("The update could not be downloaded", "Не вдалося завантажити оновлення"),
    ("No browser found", "Браузера не знайдено"),
    ("Choose a backup", "Виберіть резервну копію"),
    ("Backups", "Резервні копії"),
    ("Choose your manga folder", "Виберіть папку з манґою"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ukrainian_forms() {
        choose(2);
        let words = [(1, "1 розділ"), (2, "2 розділи"), (5, "5 розділів"), (11, "11 розділів"), (21, "21 розділ"), (112, "112 розділів")];
        for (n, text) in words {
            assert_eq!(count(n, CHAPTERS), text);
        }
        assert_eq!(fill("Page {} of {}", &[&3, &9]), "Сторінка 3 з 9");
        assert_eq!(message("The site answered with error 502"), "Сайт відповів помилкою 502");
        assert_eq!(message("Cannot save: disk full: x"), "Не вдалося зберегти: disk full: x");
        assert_eq!(message("something else"), "something else");
        choose(1);
        assert_eq!(count(1, SITES), "1 site");
        assert_eq!(tr("Library"), "Library");
    }

    /// Every text in the code has its translation, with as many places for values.
    #[test]
    fn nothing_is_left_out() {
        assert_eq!(table().len(), UKRAINIAN.len(), "a text is there twice");
        for (en, uk) in UKRAINIAN {
            assert_eq!(en.matches("{}").count(), uk.matches("{}").count(), "{en}");
        }
        let sources = [include_str!("app.rs"), include_str!("app/stats_page.rs"), include_str!("reader.rs"), include_str!("ui.rs"), include_str!("desktop.rs")];
        let mut found = 0;
        for source in sources {
            for start in ["tr(\"", "fill(\""] {
                for (i, _) in source.match_indices(start) {
                    if source[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                        continue; // The end of another name.
                    }
                    let rest = &source[i + start.len()..];
                    let mut end = 0;
                    while rest.as_bytes()[end] != b'"' {
                        end += if rest.as_bytes()[end] == b'\\' { 2 } else { 1 };
                    }
                    let text = rest[..end].replace("\\\"", "\"");
                    assert!(table().contains_key(text.as_str()), "not translated: {text}");
                    found += 1;
                }
            }
        }
        assert!(found > 200, "{found}");
    }
}
