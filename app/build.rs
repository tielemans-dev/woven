use std::path::{Path, PathBuf};

include!("build_branding.rs");
include!("build_tokens.rs");

fn write_if_changed(path: &Path, text: &str) {
    if std::fs::read_to_string(path).is_ok_and(|current| current == text) {
        return;
    }
    std::fs::write(path, text).unwrap();
}

fn watch(root: &Path, files: &[&str]) {
    for file in files {
        println!("cargo:rerun-if-changed={}", root.join(file).display());
    }
}

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let header = root.join("../core/public/browser_core.h");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap();

    println!("cargo::rustc-check-cfg=cfg(engine_header_mismatch)");
    println!("cargo::rustc-check-cfg=cfg(woven_rune)");
    native(&root, &header, &os);

    branding(&root);
    println!("cargo:rerun-if-changed={}", header.display());

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());

    let tokens = root.join("design/tokens.toml");
    let tokens_text = std::fs::read_to_string(&tokens).expect("no design/tokens.toml");
    write_if_changed(&out_dir.join("tokens.rs"), &tokens_rs(&tokens_text));
    println!("cargo:rerun-if-changed={}", tokens.display());
}

fn native(root: &Path, header: &Path, os: &str) {
    let mut host = cc::Build::new();
    host.cpp(true)
        .include(root.join("../core/public"))
        .define("NDEBUG", None);
    match os {
        "macos" => {
            let sources = [
                "platform/mac/host.mm",
                "platform/mac/drive.mm",
                "platform/mac/menu_window.mm",
                "platform/mac/mini.mm",
                "platform/mac/dictation.mm",
                "platform/mac/window_picker.mm",
                "platform/mac/document.mm",
                "platform/mac/glass.mm",
                "platform/mac/emoji.mm",
                "platform/mac/needs_you.mm",
                "platform/mac/updates.mm",
                "platform/mac/scripting.mm",
                "platform/mac/vault_unlock.mm",
            ];
            watch(
                root,
                &[
                    "platform/host.h",
                    "platform/mac/glass.h",
                    "platform/mac/menu_window.h",
                ],
            );
            watch(root, &sources);
            host.files(sources)
                .flag("-std=c++20")
                .flag("-fobjc-arc")
                .flag(format!("-F{}", root.join(".deps/Sparkle").display()));
        }
        "windows" => {
            let sources = [
                "platform/windows/host.cc",
                "platform/windows/drive.cc",
                "platform/windows/updates.cc",
                "platform/windows/ed25519.cc",
            ];
            watch(root, &["platform/host.h"]);
            watch(root, &sources);
            host.files(sources)
                .flag("/std:c++20")
                .flag("/utf-8")
                .flag("/EHsc")
                .flag("/bigobj")
                .define("UNICODE", None)
                .define("_UNICODE", None);
            for name in [
                "UPDATE_PUBLIC_KEY",
                "UPDATE_FEED",
                "UPDATE_FEED_NIGHTLY",
                "APP_TRACK",
            ] {
                println!("cargo:rerun-if-env-changed={name}");
            }
            let key_file = root.join("branding/update-key");
            println!("cargo:rerun-if-changed={}", key_file.display());
            println!("cargo:rerun-if-changed={}", root.join("branding").display());
            let key = match std::env::var("UPDATE_PUBLIC_KEY") {
                Ok(key) if !key.is_empty() => key,
                _ => std::fs::read_to_string(&key_file)
                    .map(|key| key.split_whitespace().collect())
                    .unwrap_or_default(),
            };
            let env = |name| {
                std::env::var(name)
                    .ok()
                    .filter(|value: &String| !value.is_empty())
            };
            let prod = std::env::var_os("CARGO_FEATURE_PROD").is_some();
            let local = |feed: String| feed.starts_with("http://127.0.0.1:");
            let check = !prod && env("UPDATE_FEED").is_some_and(local);
            if (prod || check) && !key.is_empty() {
                let feed = env("UPDATE_FEED").unwrap_or_else(|| {
                    std::fs::read_to_string(root.join("branding/update-feed"))
                        .expect("no branding/update-feed")
                });
                let nightly = match check {
                    true => env("UPDATE_FEED_NIGHTLY").unwrap_or_default(),
                    false => env("UPDATE_FEED_NIGHTLY").unwrap_or_else(|| {
                        std::fs::read_to_string(root.join("branding/update-feed-nightly"))
                            .unwrap_or_default()
                    }),
                };
                let quoted = |value: &str| format!("\"{value}\"");
                host.define("UPDATE_FEED", quoted(feed.trim()).as_str())
                    .define("UPDATE_FEED_NIGHTLY", quoted(nightly.trim()).as_str())
                    .define("UPDATE_PUBLIC_KEY", quoted(&key).as_str())
                    .define("APP_VERSION", quoted(env!("CARGO_PKG_VERSION")).as_str())
                    .define("APP_BUILD", quoted(&build_number(&root)).as_str());
                if check {
                    host.define("UPDATE_CHECK_BUILD", None);
                }
            }
            if env("APP_TRACK").as_deref() == Some("nightly") {
                host.define("APP_NIGHTLY", None);
            }
        }
        "linux" => {
            let id = std::fs::read_to_string(root.join("branding/id")).expect("no branding/id");
            println!(
                "cargo:rerun-if-changed={}",
                root.join("branding/id").display()
            );
            watch(root, &["platform/host.h", "platform/linux/host.cc"]);
            host.file("platform/linux/host.cc")
                .flag("-std=c++20")
                .define("APP_ID", format!("\"{}\"", id.trim()).as_str());
        }
        other => panic!("no host for {other}"),
    }
    host.compile("host");

    if os == "windows" {
        let engine = root.join(".deps/engine");
        println!(
            "cargo:rustc-link-arg-bin=Browser={}",
            engine.join("chrome.dll.lib").display()
        );
        for lib in [
            "user32",
            "gdi32",
            "dwmapi",
            "shell32",
            "ole32",
            "comctl32",
            "comdlg32",
            "windowscodecs",
            "uuid",
            "windowsapp",
            "wtsapi32",
            "advapi32",
            "winhttp",
            "bcrypt",
        ] {
            println!("cargo:rustc-link-lib={lib}");
        }
    } else if os == "macos" {
        let frameworks = root.join(".deps/Chromium.app/Contents/Frameworks");
        for arg in [
            format!("-F{}", frameworks.display()),
            "-framework".into(),
            "Chromium Framework".into(),
            "-Wl,-rpath,@executable_path/../Frameworks".into(),
        ] {
            println!("cargo:rustc-link-arg-bin=Browser={arg}");
        }
        println!("cargo:rustc-link-lib=framework=Cocoa");
        println!("cargo:rustc-link-lib=framework=Carbon");
        println!("cargo:rustc-link-lib=framework=Vision");
        println!("cargo:rustc-link-lib=framework=PDFKit");
        println!("cargo:rustc-link-lib=framework=Speech");
        println!("cargo:rustc-link-lib=framework=ScreenCaptureKit");
        println!("cargo:rustc-link-lib=framework=UserNotifications");
        println!("cargo:rustc-link-lib=framework=CoreServices");
        println!("cargo:rustc-link-lib=framework=Security");
        println!("cargo:rustc-link-lib=framework=CoreText");
        println!("cargo:rustc-link-lib=framework=ImageIO");
        println!("cargo:rustc-link-lib=framework=UniformTypeIdentifiers");
        println!("cargo:rustc-link-lib=framework=AVFoundation");
        println!("cargo:rustc-link-lib=framework=CoreMedia");
        println!("cargo:rustc-link-lib=framework=VideoToolbox");
        translator_swift(root);
    }

    if let Some(why) = engine_mismatch(&root.join(".deps/Chromium.app"), header) {
        println!("cargo:rustc-cfg=engine_header_mismatch");
        println!("cargo:rustc-env=ENGINE_HEADER_MISMATCH={why}");
    }
}

fn translator_swift(root: &Path) {
    let source = root.join("platform/mac/translate.swift");
    println!("cargo:rerun-if-changed={}", source.display());
    println!("cargo:rerun-if-env-changed=MACOSX_DEPLOYMENT_TARGET");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let library = out.join("libilo_translate.a");
    let xcrun = |args: &[&str]| -> String {
        let run = std::process::Command::new("xcrun").args(args).output();
        let run = run.expect("no xcrun, for the translator's Swift");
        assert!(run.status.success(), "xcrun {args:?} failed");
        String::from_utf8_lossy(&run.stdout).trim().to_owned()
    };
    let sdk = xcrun(&["--sdk", "macosx", "--show-sdk-path"]);
    let swiftc = PathBuf::from(xcrun(&["--find", "swiftc"]));
    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "aarch64" => "arm64",
        other => other,
    }
    .to_owned();
    let minimum = std::env::var("MACOSX_DEPLOYMENT_TARGET").unwrap_or_else(|_| "15.0".into());
    let stamp = out.join("libilo_translate.stamp");
    let compiler = std::fs::metadata(&swiftc).ok();
    let wanted = format!(
        "{arch} {minimum} {sdk} {} {:?} {:?}",
        swiftc.display(),
        compiler.as_ref().and_then(|meta| meta.modified().ok()),
        compiler.as_ref().map(|meta| meta.len()),
    );
    let modified = |path: &Path| {
        std::fs::metadata(path)
            .and_then(|meta| meta.modified())
            .ok()
    };
    let current = modified(&library)
        .zip(modified(&source))
        .is_some_and(|(built, edited)| built >= edited)
        && std::fs::read_to_string(&stamp).is_ok_and(|text| text == wanted);
    if !current {
        build_translator(&swiftc, &sdk, &arch, &minimum, &library, &source);
        std::fs::write(&stamp, &wanted).unwrap();
    }
    let toolchain = swiftc.parent().and_then(Path::parent).unwrap();
    for arg in [
        library.display().to_string(),
        format!("-L{sdk}/usr/lib/swift"),
        format!("-L{}", toolchain.join("lib/swift/macosx").display()),
        "-Wl,-rpath,/usr/lib/swift".into(),
    ] {
        println!("cargo:rustc-link-arg-bin=Browser={arg}");
    }
}

fn build_translator(
    swiftc: &Path,
    sdk: &str,
    arch: &str,
    minimum: &str,
    library: &Path,
    source: &Path,
) {
    let status = std::process::Command::new(swiftc)
        .args([
            "-parse-as-library",
            "-O",
            "-swift-version",
            "5",
            "-static",
            "-emit-library",
        ])
        .args(["-module-name", "IloTranslate", "-sdk", sdk])
        .arg("-target")
        .arg(format!("{arch}-apple-macos{minimum}"))
        .arg("-o")
        .arg(library)
        .arg(source)
        .status()
        .expect("couldn't run swiftc");
    assert!(
        status.success(),
        "swiftc couldn't build {}",
        source.display()
    );
}

fn engine_mismatch(link: &Path, header: &Path) -> Option<String> {
    let engine = std::fs::canonicalize(link).ok()?;
    println!("cargo:rerun-if-changed={}", link.display());
    if engine
        .components()
        .any(|part| part.as_os_str() == "prebuilt")
    {
        return None;
    }
    let built = engine.parent()?.join("browser_core.h.built");
    println!("cargo:rerun-if-changed={}", built.display());
    let engine = engine.display();
    let header_text = std::fs::read(header).ok()?;
    match std::fs::read(&built) {
        Ok(text) if text == header_text => None,
        Ok(_) if keeps_abi(header, &built) => {
            println!(
                "cargo:warning=the engine at {engine} was built from a core/public/browser_core.h \
                 that differs from this checkout's only in comments, spacing, new constants and \
                 types, and what this checkout appends to bc_host and bc_api, so it fits; it \
                 lacks those additions until engine/build.sh [dev]"
            );
            None
        }
        Ok(_) => Some(format!(
            "the engine at {engine} was built from another core/public/browser_core.h than this \
             checkout's, so the app would call it with shifted functions and layouts. Build it \
             from this checkout with engine/build.sh [dev], or link another with ./setup.sh."
        )),
        Err(_) => Some(format!(
            "the engine at {engine} doesn't say which core/public/browser_core.h it was built \
             from. Run engine/build.sh [dev] to record it."
        )),
    }
}

fn keeps_abi(header: &Path, built: &Path) -> bool {
    let Some(checkout) = header.ancestors().nth(3) else {
        return false;
    };
    let script = checkout.join("tools/core-same.sh");
    println!("cargo:rerun-if-changed={}", script.display());
    std::process::Command::new("bash")
        .arg(&script)
        .arg("--abi-files")
        .arg(built)
        .arg(header)
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn build_number(root: &std::path::Path) -> String {
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(root)
            .output();
        let out = out.expect("a release build needs git");
        assert!(out.status.success(), "git {args:?} failed");
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    };
    assert!(
        git(&["rev-parse", "--is-shallow-repository"]) == "false",
        "a release build needs the whole history: git fetch --unshallow"
    );
    for path in [
        git(&["rev-parse", "--git-path", "HEAD"]),
        git(&["rev-parse", "--git-path", "refs"]),
    ] {
        println!("cargo:rerun-if-changed={}", root.join(path).display());
    }
    git(&["rev-list", "--count", "HEAD"])
}
