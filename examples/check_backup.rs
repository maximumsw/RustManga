//! Shows what importing Mihon backups into a library would do, without
//! changing or saving anything:
//! cargo run --release --example check_backup -- <library folder> <backup>...
use rustmanga::backup::{import, Backup};
use rustmanga::library::{join, key, scan, Root};
use rustmanga::store::Store;

fn main() {
    let mut args = std::env::args().skip(1);
    let local = scan(&Root::Folder(args.next().expect("library folder").into())).manga;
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
        let (titles, others) = backup.online();
        println!("  {} online titles, unknown sources: {others:?}", titles.len());
        let (library, _) = join(&local, &titles, None, &Default::default());
        let report = import(&backup, &library, &mut store);
        println!("  {} titles in the backup, {report:?}", backup.manga.len());
        for m in &library {
            let progress = || m.chapters.iter().map(|c| store.progress(&key(&c.path)));
            let read = progress().filter(|p| p.read).count();
            let started = progress().filter(|p| !p.read && p.page > 0).count();
            let files = m.chapters.iter().filter(|c| c.file.is_some()).count();
            println!("  {} [{}]: {read} read, {started} started of {}, {files} files", m.title, m.source, m.chapters.len());
        }
        assert_eq!(import(&backup, &library, &mut store).read, 0, "a second import must change nothing");
    }
}
