//! Material Icons (Apache 2.0), kept as outlines in a few kilobytes and
//! drawn at any size. `examples/make_icons.rs` makes `assets/icons.bin`
//! from the font.

use ab_glyph_rasterizer::{point, Rasterizer};

macro_rules! icons {
    ($($name:ident = $file:literal,)*) => {
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
        pub enum Icon { $($name,)* }
        /// Names in the font, in the order of `Icon`.
        pub const NAMES: &[&str] = &[$($file,)*];
        pub const ALL: &[Icon] = &[$(Icon::$name,)*];
    };
}

icons! {
    Library = "collections_bookmark",
    History = "history",
    Browse = "explore",
    More = "more_horiz",
    Search = "search",
    Sort = "sort",
    Back = "arrow_back",
    Close = "close",
    Label = "label_outline",
    Favorite = "favorite",
    FavoriteBorder = "favorite_border",
    Download = "file_download",
    Downloaded = "check_circle",
    Delete = "delete_outline",
    Play = "play_arrow",
    DoneAll = "done_all",
    Settings = "settings",
    Restore = "settings_backup_restore",
    Refresh = "refresh",
    Folder = "folder_open",
    Keyboard = "keyboard",
    Info = "info",
    Public = "public",
    ReaderMode = "chrome_reader_mode",
    TwoPages = "menu_book",
    Previous = "skip_previous",
    Next = "skip_next",
    Waiting = "schedule",
    Add = "add",
    Edit = "edit",
    Up = "arrow_upward",
    ArrowDown = "arrow_downward",
    ExpandMore = "expand_more",
    ExpandLess = "expand_less",
    Language = "translate",
    Storage = "storage",
    Check = "check",
    Backspace = "backspace",
    Return = "keyboard_return",
    Update = "update",
    Stop = "stop_circle",
    Book = "auto_stories",
    Pause = "pause",
    NewReleases = "new_releases",
    Filter = "filter_list",
    Bookmark = "bookmark",
    BookmarkBorder = "bookmark_border",
    RemoveDone = "remove_done",
    Palette = "palette",
    Translate = "translate",
    Paste = "content_paste",
    Chart = "insert_chart",
    Fire = "local_fire_department",
    Trophy = "emoji_events",
    Medal = "military_tech",
    Star = "star",
    Moon = "nights_stay",
    Sun = "wb_sunny",
    Twilight = "wb_twilight",
    Timer = "timer",
    Speed = "speed",
    Flag = "flag",
    Bolt = "bolt",
    Mountain = "terrain",
    Movie = "movie",
    Calendar = "today",
    Lock = "lock",
    Shelf = "local_library",
    Move = "swap_horiz",
    Hidden = "visibility_off",
}

static DATA: &[u8] = include_bytes!("../assets/icons.bin");

/// Glyph units per em, then outlines: for each icon a curve count, then
/// curves as a kind (points minus one) and i16 points, y downwards.
pub const UNITS: f32 = 512.0;

fn outline(icon: Icon) -> &'static [u8] {
    let mut at = 0;
    let read16 = |at: usize| u16::from_le_bytes([DATA[at], DATA[at + 1]]) as usize;
    for _ in 0..icon as usize {
        let n = read16(at);
        at += 2;
        for _ in 0..n {
            at += 1 + (DATA[at] as usize + 1) * 4;
        }
    }
    let n = read16(at);
    let mut end = at + 2;
    for _ in 0..n {
        end += 1 + (DATA[end] as usize + 1) * 4;
    }
    &DATA[at..end]
}

/// Coverage of a square of `size` pixels, row by row.
pub fn render(icon: Icon, size: usize) -> Vec<u8> {
    let data = outline(icon);
    let mut r = Rasterizer::new(size, size);
    let s = size as f32 / UNITS;
    let n = u16::from_le_bytes([data[0], data[1]]) as usize;
    let mut at = 2;
    for _ in 0..n {
        let count = data[at] as usize + 1;
        let p = |i: usize| {
            let b = at + 1 + i * 4;
            let x = i16::from_le_bytes([data[b], data[b + 1]]) as f32;
            let y = i16::from_le_bytes([data[b + 2], data[b + 3]]) as f32;
            point(x * s, y * s)
        };
        match count {
            2 => r.draw_line(p(0), p(1)),
            3 => r.draw_quad(p(0), p(1), p(2)),
            _ => r.draw_cubic(p(0), p(1), p(2), p(3)),
        }
        at += 1 + count * 4;
    }
    let mut out = vec![0; size * size];
    r.for_each_pixel(|i, c| out[i] = (c.clamp(0.0, 1.0) * 255.0) as u8);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_draws() {
        for &icon in ALL {
            let px = render(icon, 24);
            assert!(px.iter().any(|&c| c > 200), "{}", NAMES[icon as usize]);
        }
    }
}
