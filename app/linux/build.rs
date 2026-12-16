include!("../build_branding.rs");

fn main() {
    branding(std::path::Path::new(".."));
    println!("cargo::rustc-check-cfg=cfg(engine_header_mismatch)");

    let out = std::env::var("OUT_DIR").unwrap();
    std::fs::write(
        format!("{out}/libwayland-client.so"),
        "/* chrome's, at load */\n",
    )
    .unwrap();
    println!("cargo:rustc-link-search=native={out}");
}
