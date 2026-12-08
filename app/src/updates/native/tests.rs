use super::*;

const PRODUCT: &str = env!("PRODUCT_NAME");

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("native-update-{name}-{}", std::process::id()));
    _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

#[test]
fn the_install_is_where_the_script_puts_it() {
    let home = Path::new("/home/someone");
    let install = Install::at(None, home);
    assert_eq!(install.share, home.join(".local/share"));
    assert_eq!(install.bin, home.join(".local/bin"));
    assert_eq!(install.app(), home.join(".local/share").join(PRODUCT));
    let data = Install::at(Some("/data".into()), home);
    assert_eq!(data.app(), Path::new("/data").join(PRODUCT));
    assert_eq!(
        Install::at(Some("relative".into()), home),
        install,
        "a relative XDG_DATA_HOME doesn't count, as the spec says"
    );
    assert_eq!(Install::at(Some("".into()), home), install);
}

#[test]
fn only_the_native_install_updates_itself() {
    let home = scratch("detect");
    let install = Install::at(None, &home);
    std::fs::create_dir_all(install.app()).unwrap();
    let chrome = install.chrome();
    assert!(install.runs(&chrome, false), "the native install");
    assert!(
        !install.runs(&chrome, true),
        "inside Flatpak, Flatpak updates"
    );
    assert!(
        !install.runs(&home.join("browser/app/build/Browser/chrome"), false),
        "a dev build"
    );
    assert!(
        !install.runs(&Path::new("/usr/lib").join(PRODUCT).join("chrome"), false),
        "a system package"
    );
    assert!(
        !install.runs(&install.app().join("chrome_crashpad_handler"), false),
        "another program in the folder"
    );
    assert!(
        !install.runs(&install.share.join(OLD).join("chrome"), false),
        "the build a swap moved aside"
    );
    _ = std::fs::remove_dir_all(&home);
}

#[test]
fn only_a_strictly_newer_release_is_offered() {
    assert!(newer("v0.3.0", "0.2.9"));
    assert!(newer("v1.0.0", "0.99.99"));
    assert!(newer("0.2.10", "0.2.9"), "numbers, not text");
    assert!(!newer("v0.2.9", "0.2.9"), "the same");
    assert!(!newer("v0.2.8", "0.2.9"), "older");
    assert!(!newer("v0.3.0-nightly.20261208", "0.2.9"), "a prerelease");
    assert!(!newer("nightly", "0.2.9"));
    assert!(!newer("v0.3", "0.2.9"));
    assert!(!newer("v0.3.0.1", "0.2.9"));
    assert!(
        newer("v0.2.10", "0.2.9-nightly"),
        "a nightly build's own version"
    );
    assert!(!newer("v0.2.9", "0.2.9+5"));
    assert!(!newer("v0.3.0", "unknown"));
}

fn release_json(tag: &str, prerelease: bool, draft: bool, assets: &[&str]) -> String {
    let assets: Vec<_> = assets
        .iter()
        .map(|name| serde_json::json!({"name": name, "browser_download_url": format!("https://x/{name}")}))
        .collect();
    serde_json::json!({"tag_name": tag, "prerelease": prerelease, "draft": draft, "assets": assets})
        .to_string()
}

#[test]
fn a_release_is_offered_only_with_the_native_tarball_and_its_checksum() {
    let both = [TARBALL, CHECKSUM, "install.sh"];
    assert_eq!(
        offered(&release_json("v0.3.0", false, false, &both), "0.2.0"),
        Ok(Some(Release {
            version: "0.3.0".into(),
            tarball: format!("https://x/{TARBALL}"),
            checksum: format!("https://x/{CHECKSUM}"),
        }))
    );
    for (json, why) in [
        (
            release_json("v0.3.0", false, false, &[TARBALL]),
            "no checksum",
        ),
        (
            release_json("v0.3.0", false, false, &[CHECKSUM]),
            "no tarball",
        ),
        (release_json("v0.3.0", true, false, &both), "a prerelease"),
        (release_json("v0.3.0", false, true, &both), "a draft"),
        (
            release_json("v0.2.0", false, false, &both),
            "the same version",
        ),
        (release_json("v0.1.0", false, false, &both), "older"),
    ] {
        assert_eq!(offered(&json, "0.2.0"), Ok(None), "{why}");
    }
    assert!(offered("not json", "0.2.0").is_err());
    assert!(offered("{}", "0.2.0").is_err());
}

#[test]
fn the_glibc_check_is_the_install_scripts() {
    assert!(glibc_runs("2.31", "2.39"));
    assert!(glibc_runs("2.31", "2.31"));
    assert!(glibc_runs("2.9", "2.31"), "numbers, not text");
    assert!(!glibc_runs("2.35", "2.31"));
    assert!(!glibc_runs("3.0", "2.99"));
    assert!(!glibc_runs("", "2.39"));
    assert!(!glibc_runs("2.31", "musl"));
    assert!(glibc_runs("2.31\n", "2.39"));
}

#[test]
fn the_checksum_is_sha256sums() {
    let dir = scratch("checksum");
    let file = dir.join("file");
    std::fs::write(&file, "hello\n").unwrap();
    let hello = "5891b5b522d5df086d0ff0b110fbd9d21bb4fc7163af34d08286a2e846f6be03";
    assert!(checksum_matches(&file, &format!("{hello}  file\n")).unwrap());
    assert!(checksum_matches(&file, &hello.to_uppercase()).unwrap());
    let other = hello.replace('5', "6");
    assert!(!checksum_matches(&file, &format!("{other}  file\n")).unwrap());
    assert!(!checksum_matches(&file, "").unwrap());
    assert!(checksum_matches(&dir.join("missing"), hello).is_err());
    _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn swapping_with_nothing_staged_leaves_the_install() {
    let home = scratch("unstaged");
    let install = Install::at(None, &home);
    std::fs::create_dir_all(install.app()).unwrap();
    std::fs::write(install.app().join("glibc"), "2.31").unwrap();
    assert!(swap(&install).is_err());
    assert!(install.app().join("glibc").exists());
    _ = std::fs::remove_dir_all(&home);
}

#[cfg(unix)]
mod staged {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::os::unix::fs::PermissionsExt;

    fn serve(files: impl FnOnce(&str) -> Vec<(String, Vec<u8>)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let files = files(&address);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request = String::new();
                if reader.read_line(&mut request).is_err() {
                    continue;
                }
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                }
                let path = request.split_whitespace().nth(1).unwrap_or("");
                let found = files.iter().find(|(name, _)| name == path);
                let (status, body) = match found {
                    Some((_, body)) => ("200 OK", body.as_slice()),
                    None => ("404 Not Found", &b""[..]),
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                _ = stream.write_all(head.as_bytes());
                _ = stream.write_all(body);
            }
        });
        address
    }

    fn tarball(dir: &Path, glibc: &str, marker: &Path) -> Vec<u8> {
        let build = dir.join("pack").join(PRODUCT);
        std::fs::create_dir_all(&build).unwrap();
        let chrome = build.join("chrome");
        std::fs::write(
            &chrome,
            format!("#!/bin/sh\necho new > '{}'\n", marker.display()),
        )
        .unwrap();
        std::fs::set_permissions(&chrome, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(build.join("glibc"), format!("{glibc}\n")).unwrap();
        let entry = format!("[Desktop Entry]\nName=New\nExec={PRODUCT} %U\nIcon={ID}\n");
        std::fs::write(build.join(format!("{ID}.desktop")), entry).unwrap();
        std::fs::write(build.join(format!("{ID}.svg")), "<svg>new</svg>").unwrap();
        let out = dir.join(TARBALL);
        let packed = std::process::Command::new("tar")
            .env("COPYFILE_DISABLE", "1")
            .arg("-cJf")
            .arg(&out)
            .arg("-C")
            .arg(dir.join("pack"))
            .arg(PRODUCT)
            .status()
            .unwrap();
        assert!(packed.success());
        std::fs::read(out).unwrap()
    }

    fn sha256(bytes: &[u8]) -> String {
        Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    fn installed(home: &Path) -> Install {
        let install = Install::at(None, home);
        let app = install.app();
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("chrome"), "old").unwrap();
        std::fs::set_permissions(app.join("chrome"), std::fs::Permissions::from_mode(0o755))
            .unwrap();
        std::fs::write(app.join("glibc"), "2.17\n").unwrap();
        let applications = install.share.join("applications");
        let icons = install.share.join("icons/hicolor/scalable/apps");
        std::fs::create_dir_all(&applications).unwrap();
        std::fs::create_dir_all(&icons).unwrap();
        std::fs::write(applications.join(format!("{ID}.desktop")), "old").unwrap();
        std::fs::write(icons.join(format!("{ID}.svg")), "old").unwrap();
        install
    }

    fn untouched(install: &Install) {
        assert_eq!(std::fs::read_to_string(install.chrome()).unwrap(), "old");
        assert!(!install.share.join(NEW).exists(), "nothing stays staged");
        assert_eq!(install.staged(), None);
    }

    struct Fixture {
        home: PathBuf,
        install: Install,
        release: Release,
        marker: PathBuf,
        server: String,
    }

    fn fixture(name: &str, glibc: &str, checksum: impl FnOnce(&[u8]) -> String) -> Fixture {
        let home = scratch(name);
        let install = installed(&home);
        let marker = home.join("started");
        let bytes = tarball(&home.join("build"), glibc, &marker);
        let sum = format!("{}  {TARBALL}\n", checksum(&bytes));
        let server = serve(|server| {
            let json = release_json("v9.0.0", false, false, &[TARBALL, CHECKSUM]);
            vec![
                (
                    "/latest".into(),
                    json.replace("https://x", server).into_bytes(),
                ),
                (format!("/{TARBALL}"), bytes),
                (format!("/{CHECKSUM}"), sum.into_bytes()),
            ]
        });
        let release = check(&format!("{server}/latest"), "0.2.0")
            .unwrap()
            .unwrap();
        Fixture {
            home,
            install,
            release,
            marker,
            server,
        }
    }

    #[test]
    fn a_checked_build_stages_then_swaps_in_and_starts() {
        let Fixture {
            home,
            install,
            release,
            marker,
            server,
        } = fixture("swap", "2.31", sha256);
        assert_eq!(release.version, "9.0.0");
        assert!(release.tarball.starts_with(&server));
        assert_eq!(
            check(&format!("{server}/latest"), "9.0.0"),
            Ok(None),
            "up to date"
        );
        assert!(check(&format!("{server}/missing"), "0.2.0").is_err());

        let temp = home.join("tmp");
        stage(&install, &release, Some("2.39"), &temp).unwrap();
        assert!(!temp.exists(), "the download goes once it's unpacked");
        assert_eq!(install.staged().as_deref(), Some("9.0.0"));
        assert_eq!(
            std::fs::read_to_string(install.chrome()).unwrap(),
            "old",
            "staging leaves the install as it is"
        );
        stage(&install, &release, Some("2.39"), &temp).unwrap();

        swap(&install).unwrap();
        assert!(
            std::fs::read_to_string(install.chrome())
                .unwrap()
                .contains("echo new")
        );
        assert!(!install.app().join(STAGED).exists());
        assert_eq!(install.staged(), None);
        let moved = install.share.join(OLD).join("chrome");
        assert_eq!(
            std::fs::read_to_string(&moved).unwrap(),
            "old",
            "the old build moves aside"
        );
        let desktop = install.share.join(format!("applications/{ID}.desktop"));
        let command = install.bin.join(PRODUCT);
        assert_eq!(
            std::fs::read_to_string(desktop).unwrap(),
            format!(
                "[Desktop Entry]\nName=New\nExec=\"{}\" %U\nIcon={ID}\n",
                command.display()
            )
        );
        let icon = install
            .share
            .join(format!("icons/hicolor/scalable/apps/{ID}.svg"));
        assert_eq!(std::fs::read_to_string(icon).unwrap(), "<svg>new</svg>");
        install.tidy();
        assert!(
            !install.share.join(OLD).exists(),
            "and goes at the next launch"
        );

        relaunch(&install, &home.join("SingletonLock")).unwrap();
        let started = (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(50));
            std::fs::read_to_string(&marker).is_ok_and(|text| text == "new\n")
        });
        assert!(started, "the new build starts once the lock is gone");
        _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_download_that_doesnt_match_its_checksum_leaves_the_install() {
        let Fixture {
            home,
            install,
            release,
            ..
        } = fixture("mismatch", "2.31", |bytes| sha256(&[bytes, b"x"].concat()));
        let failed = stage(&install, &release, Some("2.39"), &home.join("tmp")).unwrap_err();
        assert!(failed.contains("checksum"), "{failed}");
        untouched(&install);
        assert!(!home.join("tmp").exists());
        _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_build_for_a_newer_glibc_leaves_the_install() {
        let Fixture {
            home,
            install,
            release,
            ..
        } = fixture("glibc", "2.40", sha256);
        let failed = stage(&install, &release, Some("2.39"), &home.join("tmp")).unwrap_err();
        assert!(
            failed.contains("glibc) 2.40 or later; this system has 2.39"),
            "{failed}"
        );
        untouched(&install);
        assert!(
            stage(&install, &release, None, &home.join("tmp")).is_err(),
            "no glibc"
        );
        untouched(&install);
        _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_failed_download_leaves_the_install() {
        let home = scratch("offline");
        let install = installed(&home);
        let server = serve(|_| Vec::new());
        let release = Release {
            version: "9.0.0".into(),
            tarball: format!("{server}/{TARBALL}"),
            checksum: format!("{server}/{CHECKSUM}"),
        };
        assert!(stage(&install, &release, Some("2.39"), &home.join("tmp")).is_err());
        untouched(&install);
        _ = std::fs::remove_dir_all(&home);
    }
}
