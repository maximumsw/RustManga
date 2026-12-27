//! New versions of the app, from its releases on GitHub.

use serde_json::Value;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The newest release, as GitHub describes it.
pub const RELEASES: &str = "https://api.github.com/repos/maximumsw/RustManga/releases/latest";
/// Where people can download a release by hand.
pub const PAGE: &str = "https://github.com/maximumsw/RustManga/releases/latest";

#[derive(Clone, PartialEq, Debug)]
pub struct Release {
    pub version: String,
    /// What changed, line by line, as plain text.
    pub notes: Vec<String>,
    /// The file for this system, if the release has one.
    pub file: Option<String>,
    /// The release's page on GitHub.
    pub page: String,
}

/// The running program's file. Asked for first as the app starts: on Linux the
/// answer follows the file, which an update moves aside or deletes.
pub fn program() -> std::io::Result<PathBuf> {
    static PROGRAM: OnceLock<PathBuf> = OnceLock::new();
    match PROGRAM.get() {
        Some(exe) => Ok(exe.clone()),
        None => std::env::current_exe().map(|exe| PROGRAM.get_or_init(|| exe).clone()),
    }
}

/// The kind of Linux package the program came in, which then brings the new
/// versions as well.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Package {
    Deb,
    Rpm,
}

impl Package {
    /// How a file of this kind begins.
    pub fn magic(self) -> &'static [u8] {
        match self {
            Package::Deb => b"!<arch>",
            Package::Rpm => b"\xed\xab\xee\xdb",
        }
    }

    pub fn file_name(self) -> &'static str {
        match self {
            Package::Deb => "rustmanga.deb",
            Package::Rpm => "rustmanga.rpm",
        }
    }

    /// The system's own command that installs a file.
    fn installer(self) -> &'static [&'static str] {
        match self {
            Package::Deb => &["/usr/bin/apt-get", "install", "-y", "-o", "DPkg::Lock::Timeout=60"],
            Package::Rpm if Path::new("/usr/bin/zypper").exists() => {
                &["/usr/bin/zypper", "--non-interactive", "install", "--allow-unsigned-rpm"]
            }
            Package::Rpm => &["/usr/bin/dnf", "install", "-y"],
        }
    }
}

/// The package this program was installed from, if any.
pub fn package() -> Option<Package> {
    static PACKAGE: OnceLock<Option<Package>> = OnceLock::new();
    *PACKAGE.get_or_init(|| {
        let exe = Path::new("/usr/bin/rustmanga");
        if !cfg!(target_os = "linux") || !program().is_ok_and(|p| p == exe) {
            return None;
        }
        if Path::new("/var/lib/dpkg/info/rustmanga.list").exists() {
            return Some(Package::Deb);
        }
        let owned = std::process::Command::new("rpm").arg("-qf").arg(exe).output();
        owned.is_ok_and(|o| o.status.success()).then_some(Package::Rpm)
    })
}

/// Whether the installer for Windows put the program here, which then brings the
/// new versions as well: it leaves its own remover next to the program.
pub fn installed() -> bool {
    cfg!(windows) && program().is_ok_and(|exe| exe.with_file_name("unins000.exe").exists())
}

/// Has the system install a package, which asks for the password.
pub fn install_package(kind: Package, file: &Path) -> Result<(), String> {
    let mut command = std::process::Command::new("pkexec");
    command.args(kind.installer()).arg(file);
    let done = command.stdin(std::process::Stdio::null()).output();
    match done.map(|o| o.status.code()) {
        Ok(Some(0)) => Ok(()),
        // The password was not given.
        Ok(Some(126 | 127)) => Err("The installation was not allowed".into()),
        Ok(_) => Err("The package could not be installed".into()),
        Err(_) => Err("Get the package from GitHub to update".into()),
    }
}

/// End of the name of the release file this system needs.
pub fn wanted() -> Option<&'static str> {
    if let Some(kind) = package() {
        let end = match kind {
            Package::Deb => "linux-amd64.deb",
            Package::Rpm => "linux-x86_64.rpm",
        };
        cfg!(target_arch = "x86_64").then_some(end)
    } else if cfg!(target_os = "android") {
        Some(".apk")
    } else if cfg!(all(windows, target_arch = "x86_64")) {
        Some(if installed() { "windows-x64-setup.exe" } else { "windows-x64.zip" })
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("linux-x64.tar.gz")
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some("macos-arm64.zip")
    } else {
        None
    }
}

fn number(v: &str) -> Vec<u32> {
    v.trim().trim_start_matches('v').split('.').map(|n| n.parse().unwrap_or(0)).collect()
}

/// Whether version `a` comes after `b`.
pub fn newer(a: &str, b: &str) -> bool {
    number(a) > number(b)
}

/// Reads GitHub's answer; `None` when the release is not newer than `current`.
pub fn parse(json: &str, current: &str, wanted: Option<&str>) -> Result<Option<Release>, String> {
    let v: Value = serde_json::from_str(json).map_err(|_| "Unexpected answer from GitHub".to_string())?;
    let Some(tag) = v["tag_name"].as_str() else {
        return Err(v["message"].as_str().map_or("No release found".into(), |m| format!("GitHub: {m}")));
    };
    let version = tag.trim_start_matches('v').to_string();
    if !newer(&version, current) {
        return Ok(None);
    }
    let notes = v["body"]
        .as_str()
        .unwrap_or("")
        .lines()
        .map(|l| l.trim().trim_start_matches(['-', '*']).trim().replace("**", "").replace('`', ""))
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();
    let file = wanted.and_then(|end| {
        let assets = v["assets"].as_array()?;
        let a = assets.iter().find(|a| a["name"].as_str().is_some_and(|n| n.ends_with(end)))?;
        a["browser_download_url"].as_str().map(str::to_string)
    });
    let page = v["html_url"].as_str().filter(|u| u.starts_with("https://github.com/")).unwrap_or(PAGE).to_string();
    Ok(Some(Release { version, notes, file, page }))
}

/// Name of the program inside a release archive.
fn program_name() -> &'static str {
    if cfg!(windows) {
        "rustmanga.exe"
    } else {
        "rustmanga"
    }
}

/// Takes the program out of a release archive (zip or tar.gz).
pub fn unpack(archive: &[u8], name: &str) -> Result<Vec<u8>, String> {
    let bad = |_| "The download is damaged".to_string();
    let is_it = |path: &str| path.rsplit(['/', '\\']).next() == Some(name);
    let mut out = Vec::new();
    if archive.starts_with(b"PK") {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(archive)).map_err(bad)?;
        let index = (0..zip.len()).find(|&i| zip.by_index(i).is_ok_and(|f| is_it(f.name())));
        let i = index.ok_or("The program is missing from the download")?;
        zip.by_index(i).map_err(bad)?.read_to_end(&mut out).map_err(|_| "The download is damaged")?;
    } else {
        let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
        let mut found = false;
        for entry in tar.entries().map_err(|_| "The download is damaged")? {
            let mut entry = entry.map_err(|_| "The download is damaged")?;
            let path = entry.path().map_err(|_| "The download is damaged")?.to_string_lossy().into_owned();
            if is_it(&path) {
                entry.read_to_end(&mut out).map_err(|_| "The download is damaged")?;
                found = true;
                break;
            }
        }
        if !found {
            return Err("The program is missing from the download".into());
        }
    }
    if out.len() < 1024 {
        return Err("The download is damaged".into());
    }
    Ok(out)
}

/// Where the replaced program waits to be deleted.
fn old_path(exe: &Path) -> PathBuf {
    exe.with_file_name(if cfg!(windows) { "rustmanga.old.exe" } else { "rustmanga.old" })
}

/// Puts the program from a release archive in place of `exe`. The running
/// program keeps going; the new one starts next time. Windows lets a running
/// program be renamed but not overwritten, so it is moved aside first.
pub fn replace(exe: &Path, archive: &[u8]) -> Result<(), String> {
    let program = unpack(archive, program_name())?;
    let fresh = exe.with_file_name(if cfg!(windows) { "rustmanga.new.exe" } else { "rustmanga.new" });
    let cannot = |e: std::io::Error| format!("Cannot replace the program: {e}");
    std::fs::write(&fresh, &program).map_err(cannot)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fresh, std::fs::Permissions::from_mode(0o755)).map_err(cannot)?;
    }
    let old = old_path(exe);
    let _ = std::fs::remove_file(&old);
    if let Err(e) = std::fs::rename(exe, &old) {
        let _ = std::fs::remove_file(&fresh);
        return Err(cannot(e));
    }
    if let Err(e) = std::fs::rename(&fresh, exe) {
        let _ = std::fs::rename(&old, exe);
        let _ = std::fs::remove_file(&fresh);
        return Err(cannot(e));
    }
    Ok(())
}

/// Deletes the program an update replaced, once it no longer runs.
pub fn tidy(exe: &Path) {
    let _ = std::fs::remove_file(old_path(exe));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const ANSWER: &str = r#"{"tag_name":"v0.12.0","html_url":"https://github.com/o/r/releases/tag/v0.12.0","body":"- Updates\n- **Bold** `code`\n\n## Skip","assets":[
        {"name":"RustManga-0.12.0-linux-x64.tar.gz","browser_download_url":"https://d/l.tgz"},
        {"name":"RustManga-0.12.0-windows-x64.zip","browser_download_url":"https://d/w.zip"},
        {"name":"RustManga-0.12.0-windows-x64-setup.exe","browser_download_url":"https://d/w.exe"},
        {"name":"rustmanga.apk","browser_download_url":"https://d/a.apk"}]}"#;

    #[test]
    fn releases() {
        assert!(newer("0.10.10", "0.10.9") && newer("1.0", "0.99.0") && !newer("v0.11.0", "0.11.0"));
        let r = parse(ANSWER, "0.11.0", Some(".apk")).unwrap().unwrap();
        assert_eq!(r.version, "0.12.0");
        assert_eq!(r.notes, ["Updates", "Bold code"]);
        assert_eq!(r.file.as_deref(), Some("https://d/a.apk"));
        assert_eq!(r.page, "https://github.com/o/r/releases/tag/v0.12.0");
        assert_eq!(parse(ANSWER, "0.11.0", Some("windows-x64.zip")).unwrap().unwrap().file.as_deref(), Some("https://d/w.zip"));
        assert_eq!(parse(ANSWER, "0.11.0", Some("windows-x64-setup.exe")).unwrap().unwrap().file.as_deref(), Some("https://d/w.exe"));
        assert_eq!(parse(ANSWER, "0.11.0", None).unwrap().unwrap().file, None);
        assert_eq!(parse(ANSWER, "0.12.0", Some(".apk")), Ok(None));
        assert!(parse(r#"{"message":"Not Found"}"#, "0.1.0", None).unwrap_err().contains("Not Found"));
    }

    #[test]
    fn program_is_replaced() {
        let dir = std::env::temp_dir().join(format!("rustmanga-update-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join(program_name());
        std::fs::write(&exe, b"old").unwrap();
        let program = vec![7u8; 4096];
        // A zip, as for Windows.
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        zip.start_file::<_, ()>(program_name(), Default::default()).unwrap();
        zip.write_all(&program).unwrap();
        let zip = zip.finish().unwrap().into_inner();
        replace(&exe, &zip).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), program);
        assert_eq!(std::fs::read(old_path(&exe)).unwrap(), b"old");
        tidy(&exe);
        assert!(!old_path(&exe).exists());
        // A tar.gz with a folder, as for Linux.
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        let mut header = tar::Header::new_gnu();
        header.set_size(5000);
        header.set_mode(0o755);
        tar.append_data(&mut header, format!("RustManga-linux/{}", program_name()), &[9u8; 5000][..]).unwrap();
        let tgz = tar.into_inner().unwrap().finish().unwrap();
        replace(&exe, &tgz).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), [9u8; 5000]);
        assert!(replace(&exe, b"nonsense").is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), [9u8; 5000]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
