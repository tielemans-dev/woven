include!("../build_branding.rs");

fn main() {
    branding(std::path::Path::new(".."));
    let engine = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.deps/engine");
    println!(
        "cargo:rustc-link-arg={}",
        engine.join("chrome.dll.lib").display()
    );
    println!("cargo::rustc-check-cfg=cfg(engine_header_mismatch)");
}
