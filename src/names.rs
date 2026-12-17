//! Name handling: natural ordering and chapter numbers (after Mihon's
//! ChapterRecognition, reduced to what ordering needs).

use std::cmp::Ordering;

/// Case-insensitive comparison where digit runs compare as numbers.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    let (mut a, mut b) = (a.as_str(), b.as_str());
    loop {
        let (Some(ca), Some(cb)) = (a.chars().next(), b.chars().next()) else {
            return a.len().cmp(&b.len());
        };
        let order = if ca.is_ascii_digit() && cb.is_ascii_digit() {
            let (da, db) = (digits(a), digits(b));
            a = &a[da.len()..];
            b = &b[db.len()..];
            let (ta, tb) = (da.trim_start_matches('0'), db.trim_start_matches('0'));
            ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb))
        } else {
            a = &a[ca.len_utf8()..];
            b = &b[cb.len_utf8()..];
            ca.cmp(&cb)
        };
        if order != Ordering::Equal {
            return order;
        }
    }
}

fn digits(s: &str) -> &str {
    &s[..s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len())]
}

/// A decimal number at the start of `s`, with the length it takes up.
fn number_at(s: &str) -> Option<(f64, usize)> {
    let whole = digits(s).len();
    if whole == 0 {
        return None;
    }
    let mut len = whole;
    if let Some(rest) = s[whole..].strip_prefix(['.', ',']) {
        let d = digits(rest).len();
        if d > 0 {
            len += 1 + d;
        }
    }
    s[..len].replace(',', ".").parse().ok().map(|v| (v, len))
}

/// Finds `word`, optional punctuation, then a number. The word must not
/// continue a longer one. Returns the value and the byte range it covers.
fn tagged_number(s: &str, words: &[&str]) -> Option<(f64, usize, usize)> {
    for word in words {
        for (start, _) in s.match_indices(word) {
            if s[..start].chars().next_back().is_some_and(char::is_alphabetic) {
                continue;
            }
            let after = start + word.len();
            let gap = s[after..].len() - s[after..].trim_start_matches(['.', ' ', '-', '#', ':']).len();
            if let Some((v, len)) = number_at(&s[after + gap..]) {
                return Some((v, start, after + gap + len));
            }
        }
    }
    None
}

/// Volume (0 when absent) and chapter number read from a chapter name.
pub fn chapter_number(title: &str, name: &str) -> Option<(f64, f64)> {
    let mut s = name.to_lowercase().replace(&title.to_lowercase(), " ");
    let mut volume = 0.0;
    if let Some((v, from, to)) = tagged_number(&s, &["volume", "vol", "season", "том", "v", "s"]) {
        volume = v;
        s.replace_range(from..to, " ");
    }
    let tags = ["chapter", "chap", "ch", "episode", "ep", "розділ", "глава", "#"];
    if let Some((v, ..)) = tagged_number(&s, &tags) {
        return Some((volume, v));
    }
    let first = s.find(|c: char| c.is_ascii_digit())?;
    number_at(&s[first..]).map(|(v, _)| (volume, v))
}

/// Removes the "_1a2b3c" suffix Mihon adds to downloaded chapter names.
pub fn strip_download_hash(name: &str) -> &str {
    download_hash(name).map_or(name, |h| &name[..name.len() - h.len() - 1])
}

/// That suffix: the start of the MD5 of the chapter's address.
pub fn download_hash(name: &str) -> Option<&str> {
    let (head, tail) = name.rsplit_once('_')?;
    let hex = tail.len() == 6 && tail.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    (hex && !head.is_empty()).then_some(tail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_order() {
        let mut v = vec!["Page 10", "page 2", "Page 1", "page 002b", "Z", "a"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, ["a", "Page 1", "page 2", "page 002b", "Page 10", "Z"]);
    }

    #[test]
    fn numbers_from_names() {
        let n = |s| chapter_number("My Manga", s);
        assert_eq!(n("Vol.1 Ch. 4: Misrepresentation"), Some((1.0, 4.0)));
        assert_eq!(n("My Manga 567: Down"), Some((0.0, 567.0)));
        assert_eq!(n("Том 3. Розділ 12.5"), Some((3.0, 12.5)));
        assert_eq!(n("Group2_Chapter 386"), Some((0.0, 386.0)));
        assert_eq!(n("S3 - Chapter 20"), Some((3.0, 20.0)));
        assert_eq!(n("Afterword"), None);
        assert_eq!(chapter_number("Area 51", "Area 51 7"), Some((0.0, 7.0)));
    }

    #[test]
    fn download_hash() {
        assert_eq!(strip_download_hash("Chapter 5_0a1b2c"), "Chapter 5");
        assert_eq!(strip_download_hash("Chapter_special"), "Chapter_special");
    }
}
