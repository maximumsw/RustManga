/// Gives the program for Windows its icon; `windows/icon.py` makes the file.
fn main() {
    println!("cargo:rerun-if-changed=windows/rustmanga.res");
    if std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|e| e == "msvc") {
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        println!("cargo:rustc-link-arg-bins={dir}/windows/rustmanga.res");
    }
}
