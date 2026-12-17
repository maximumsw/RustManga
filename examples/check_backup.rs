//! Shows what importing Mihon backups into a library would do, without
//! changing or saving anything:
//! cargo run --release --example check_backup -- <library folder> <backup>...
use rustmanga::backup::{import, Backup};
use rustmanga::library::{key, scan, Root};
use rustmanga::store::Store;

fn main() {
    let mut args = std::env::args().skip(1);
    let library = scan(&Root::Folder(args.next().expect("library folder").into())).manga;
    for file in args {
        println!("{file}");
        let backup = match Backup::open(file.as_ref()) {
            Ok(b) => b,
            Err(e) => {
                println!("  {e}");
                continue;
            }
        };
        let mut store = Store::load(None);
        let report = import(&backup, &library, &mut store);
        println!("  {} titles in the backup, {report:?}", backup.manga.len());
        for m in &library {
            let progress = || m.chapters.iter().map(|c| store.progress(&key(&c.path)));
            let read = progress().filter(|p| p.read).count();
            let started = progress().filter(|p| !p.read && p.page > 0).count();
            println!("  {} [{}]: {read} read, {started} started of {}", m.title, m.source, m.chapters.len());
        }
        assert_eq!(import(&backup, &library, &mut store).read, 0, "a second import must change nothing");
    }
}
