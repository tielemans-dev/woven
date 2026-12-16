fn branding(root: &std::path::Path) {
    let name = match std::env::var_os("CARGO_FEATURE_REWORK") {
        Some(_) => root.join("branding/rework/name"),
        None => root.join("branding/name"),
    };
    let name_text = std::fs::read_to_string(&name).expect("no branding/name");
    println!("cargo:rustc-env=APP_NAME={}", name_text.trim());
    println!("cargo:rerun-if-changed={}", name.display());
    let id = match std::env::var_os("CARGO_FEATURE_REWORK") {
        Some(_) => root.join("branding/rework/id"),
        None => root.join("branding/id"),
    };
    let id_text = std::fs::read_to_string(&id).expect("no branding/id");
    println!("cargo:rustc-env=APP_ID={}", id_text.trim());
    println!("cargo:rerun-if-changed={}", id.display());
    if std::env::var_os("CARGO_FEATURE_REWORK").is_some() {
        println!("cargo:rustc-env=APP_REWORK=1");
    }
    let product = root.join("branding/product");
    let product_text = std::fs::read_to_string(&product).expect("no branding/product");
    println!("cargo:rustc-env=PRODUCT_NAME={}", product_text.trim());
    let mut letters = product_text.trim().chars();
    let initial = letters.next().expect("empty product name").to_uppercase();
    println!(
        "cargo:rustc-env=PRODUCT_TITLE={initial}{}",
        letters.as_str()
    );
    println!("cargo:rerun-if-changed={}", product.display());
    let command = match std::env::var_os("CARGO_FEATURE_REWORK") {
        Some(_) => {
            let file = root.join("branding/rework/command");
            println!("cargo:rerun-if-changed={}", file.display());
            std::fs::read_to_string(&file).expect("no branding/rework/command")
        }
        None => product_text.clone(),
    };
    let command = command.trim();
    println!("cargo:rustc-env=COMMAND_NAME={command}");
    println!(
        "cargo:rustc-env=PRODUCT_AS={}_AS",
        command.to_uppercase().replace('-', "_")
    );
    println!(
        "cargo:rustc-env=PRODUCT_SESSION={}_SESSION",
        command.to_uppercase().replace('-', "_")
    );
    for (file, variable) in [
        ("branding/site", "APP_SITE"),
        ("branding/issues", "APP_ISSUES"),
    ] {
        let path = root.join(file);
        let url = std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("no {file}"));
        println!("cargo:rustc-env={variable}={}", url.trim());
        println!("cargo:rerun-if-changed={}", path.display());
    }
    let sync_server = std::fs::read_to_string(root.join("branding/sync-server"));
    println!(
        "cargo:rustc-env=SYNC_SERVER={}",
        sync_server.unwrap_or_default().trim()
    );
    println!("cargo:rerun-if-changed={}", root.join("branding").display());
}
