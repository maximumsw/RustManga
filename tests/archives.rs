//! Every archive format, made on the spot and read back.

use rustmanga::archive;
use rustmanga::library::{pages, Page};
use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn temp(tag: &str) -> Temp {
    let t = Temp(std::env::temp_dir().join(format!("rustmanga-arc-{tag}-{}", std::process::id())));
    let _ = fs::remove_dir_all(&t.0);
    fs::create_dir_all(&t.0).unwrap();
    t
}

/// Page `i`: different sizes, half noise and half text, so it does compress.
fn page(i: usize) -> Vec<u8> {
    let mut seed = i as u32 + 1;
    let noise = (0..3000 + i * 777).map(|_| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 24) as u8
    });
    noise.chain(format!("page {i} ").into_bytes().repeat(400)).collect()
}

/// Files in an unhelpful order, with things that are not pages.
fn files() -> Vec<(String, Vec<u8>)> {
    let mut v = vec![("ch/info.txt".to_string(), b"hello".to_vec())];
    v.extend([10, 2, 1, 3, 11].map(|i| (format!("ch/{i}.jpg"), page(i))));
    v.push(("__MACOSX/ch/1.jpg".into(), b"junk".to_vec()));
    v.push(("ch/empty.png.txt".into(), Vec::new()));
    v
}

const WANT: [usize; 5] = [1, 2, 3, 10, 11];

fn rar(version: rars::version::ArchiveVersion, solid: bool, password: Option<&[u8]>) -> Vec<u8> {
    let mut b = rars::Builder::new(version).solid(solid);
    if let Some(p) = password {
        b = b.password(Some(p.to_vec()));
    }
    for (name, data) in files() {
        b.add_bytes(name.into_bytes(), data, None, None).unwrap();
    }
    b.to_bytes().unwrap()
}

fn seven(solid: bool) -> Vec<u8> {
    use sevenz_rust2::{ArchiveEntry, ArchiveWriter, SourceReader};
    let mut w = ArchiveWriter::new(Cursor::new(Vec::new())).unwrap();
    if solid {
        let (entries, data): (Vec<_>, Vec<_>) =
            files().into_iter().map(|(n, d)| (ArchiveEntry::new_file(&n), SourceReader::new(Cursor::new(d)))).unzip();
        w.push_archive_entries(entries, data).unwrap();
    } else {
        for (n, d) in files() {
            w.push_archive_entry(ArchiveEntry::new_file(&n), Some(Cursor::new(d))).unwrap();
        }
    }
    w.finish().unwrap().into_inner()
}

fn tar() -> Vec<u8> {
    let mut t = tar::Builder::new(Vec::new());
    for (n, d) in files() {
        let mut h = tar::Header::new_gnu();
        h.set_size(d.len() as u64);
        h.set_mode(0o644);
        // Longer than a plain header can hold.
        let n = n.replace("ch/", &format!("{}/", "long folder name ".repeat(10)));
        t.append_data(&mut h, n, &d[..]).unwrap();
    }
    t.into_inner().unwrap()
}

fn zip(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (n, d) in files {
        z.start_file(n.as_str(), zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(d).unwrap();
    }
    z.finish().unwrap().into_inner()
}

fn epub() -> Vec<u8> {
    let text = |n: &str, s: &str| (n.to_string(), s.as_bytes().to_vec());
    let mut f = vec![
        text("META-INF/container.xml", r#"<container><rootfiles><rootfile full-path="OEBPS/a.opf"/></rootfiles></container>"#),
        text(
            "OEBPS/a.opf",
            r#"<package><manifest>
            <item id="b" href="Text/b.xhtml" media-type="application/xhtml+xml"/>
            <item href="Text/a.xhtml" id="a"/><item id="pic" href="Images/z.jpg"/>
            </manifest><spine><itemref idref="a"/><itemref idref="missing"/><itemref idref="b"/></spine></package>"#,
        ),
        text("OEBPS/Text/a.xhtml", r#"<svg><image xlink:href="../Images/z%201.jpg"/></svg><img src='../Images/y.jpg'/>"#),
        text("OEBPS/Text/b.xhtml", r#"<img class="p" src="../Images/y.jpg"/><img src="../Images/a.jpg">"#),
    ];
    for (n, i) in [("a", 3), ("unused", 9), ("y", 2), ("z 1", 1)] {
        f.push((format!("OEBPS/Images/{n}.jpg"), page(i)));
    }
    zip(&f)
}

fn check(path: &Path, want: &[usize]) {
    let found = pages(path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    assert_eq!(found.len(), want.len(), "{path:?}");
    // From the middle on, then backwards, like somebody who resumes reading.
    for i in (want.len() / 2..want.len()).chain((0..want.len() / 2).rev()) {
        let data = found[i].read(&|| false).unwrap_or_else(|e| panic!("{path:?}: {e}"));
        assert!(*data == page(want[i]), "{path:?} page {i}");
        assert!(found[i].read_alone().unwrap() == page(want[i]), "{path:?} page {i} alone");
    }
}

/// All in one test, as only one unpacked chapter is kept at a time.
#[test]
fn every_format_reads_back() {
    use rars::version::ArchiveVersion::*;
    let t = temp("all");
    let files = files();
    let cases = [
        ("plain.cbz", zip(&files)),
        ("really a zip.cbr", zip(&files)),
        ("rar4.cbr", rar(Rar29, false, None)),
        ("rar4 solid.rar", rar(Rar29, true, None)),
        ("rar5.cbr", rar(Rar50, false, None)),
        ("rar5 solid.CBR", rar(Rar50, true, None)),
        ("seven.cb7", seven(false)),
        ("seven solid.7z", seven(true)),
        ("tape.cbt", tar()),
    ];
    for (name, data) in &cases {
        let path = t.0.join(name);
        fs::write(&path, data).unwrap();
        check(&path, &WANT);
        assert_eq!(&fs::read(&path).unwrap(), data, "archives are only read");

        // Cut off or damaged: an error at most, and never a hang.
        for broken in [data[..data.len() * 2 / 3].to_vec(), {
            let mut d = data.clone();
            let n = d.len();
            d[n / 3..n / 3 + 200].fill(0x55);
            d
        }] {
            let path = t.0.join(format!("broken {name}"));
            fs::write(&path, broken).unwrap();
            for p in pages(&path).unwrap_or_default() {
                let _ = p.read(&|| false);
                let _ = p.read_alone();
            }
            archive::keep_only(None);
        }
    }

    let book = t.0.join("book.epub");
    fs::write(&book, epub()).unwrap();
    check(&book, &[1, 2, 3]);

    let secret = t.0.join("secret.cbr");
    fs::write(&secret, rar(Rar50, false, Some(b"pw"))).unwrap();
    let found = pages(&secret).unwrap();
    assert!(matches!(found[0], Page::Packed(..)));
    assert_eq!(found[0].read(&|| false).unwrap_err(), "Password-protected archive");
    assert_eq!(found[0].read(&|| true).unwrap_err(), "Closed");
}
