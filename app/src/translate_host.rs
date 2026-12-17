use std::cell::OnceCell;

use super::*;
use browser::shell::Translation;
use browser::woven2_settings::languages::{Translator, primary_code, read_languages};

thread_local! {
    static READS: RefCell<HashMap<u64, Read>> = RefCell::default();
    static NEXT_READ: Cell<u64> = const { Cell::new(1) };
    static SYSTEM: OnceCell<Option<String>> = const { OnceCell::new() };
    static CHOSEN: OnceCell<RefCell<Option<String>>> = const { OnceCell::new() };
    static PREFERRED: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
}

struct Read {
    request: u64,
    from: String,
    to: String,
}

fn stand_in() -> bool {
    std::env::var_os("BROWSER_DRIVE").is_some()
        && std::env::var("BROWSER_TRANSLATE").as_deref() == Ok("stand-in")
}

pub(crate) fn system() -> Option<String> {
    SYSTEM.with(|system| {
        system
            .get_or_init(|| match stand_in() {
                true => Some("en".into()),
                false => system_target(),
            })
            .clone()
    })
}

pub(crate) fn target() -> Option<String> {
    let system = system()?;
    Some(chosen().unwrap_or(system))
}

fn chosen_path() -> String {
    format!("{}/Translate Into", crate::profile_dir())
}

fn with_chosen<R>(run: impl FnOnce(&RefCell<Option<String>>) -> R) -> R {
    CHOSEN.with(|chosen| {
        run(chosen.get_or_init(|| {
            let text = std::fs::read_to_string(chosen_path()).unwrap_or_default();
            RefCell::new(primary_code(&text))
        }))
    })
}

pub(crate) fn chosen() -> Option<String> {
    with_chosen(|chosen| chosen.borrow().clone())
}

pub(crate) fn choose(language: Option<&str>) -> bool {
    let code = match language {
        Some(language) => match primary_code(language) {
            Some(code) => Some(code),
            None => return false,
        },
        None => None,
    };
    let written = match &code {
        Some(code) => browser::agents::clients::write_private(
            std::path::Path::new(&chosen_path()),
            format!("{code}\n").as_bytes(),
        ),
        None => match std::fs::remove_file(chosen_path()) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            done => done,
        },
    };
    if let Err(error) = written {
        log!("couldn't keep the language pages translate into: {error}");
        return false;
    }
    log!(
        "browser: translate into {}",
        code.as_deref().unwrap_or("system")
    );
    with_chosen(|chosen| *chosen.borrow_mut() = code);
    forget_reads();
    true
}

pub(crate) fn forget_reads() {
    PREFERRED.with_borrow_mut(|preferred| *preferred = None);
}

pub(crate) fn reads(language: &str) -> bool {
    PREFERRED.with_borrow_mut(|preferred| {
        let preferred = preferred.get_or_insert_with(|| {
            let listed = match stand_in() {
                true => std::env::var("BROWSER_TRANSLATE_READS").unwrap_or_default(),
                false => system_preferred(),
            };
            read_languages(&listed, &bc_safe::languages(), target())
        });
        preferred.iter().any(|code| code == language)
    })
}

#[cfg(target_os = "macos")]
fn system_target() -> Option<String> {
    let mut out = [0 as c_char; 64];
    let found = unsafe { platform::host_translation_target(out.as_mut_ptr(), out.len()) };
    found.then(|| {
        unsafe { CStr::from_ptr(out.as_ptr()) }
            .to_string_lossy()
            .into_owned()
    })
}

#[cfg(not(target_os = "macos"))]
fn system_target() -> Option<String> {
    None
}

#[cfg(target_os = "macos")]
pub(crate) fn system_preferred() -> String {
    let mut out = [0 as c_char; 512];
    match unsafe { platform::host_preferred_languages(out.as_mut_ptr(), out.len()) } {
        true => unsafe { CStr::from_ptr(out.as_ptr()) }
            .to_string_lossy()
            .into_owned(),
        false => String::new(),
    }
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn system_preferred() -> String {
    String::new()
}

fn always_path() -> String {
    format!("{}/Always Translated", crate::profile_dir())
}

pub(crate) fn initialize(cx: &mut App) {
    cx.set_global(Translator {
        system,
        system_languages: system_preferred,
        name: language_name,
        chosen,
        choose,
        languages_changed: forget_reads,
        open_settings,
        save_always,
    });
    let text = std::fs::read_to_string(always_path()).unwrap_or_default();
    let languages = (text.lines())
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| SharedString::from(line.to_owned()))
        .collect();
    cx.set_global(shell::AlwaysTranslated(languages));
}

pub(crate) fn save_always(languages: &[SharedString]) {
    let text: String = languages
        .iter()
        .map(|language| format!("{language}\n"))
        .collect();
    if let Err(error) = browser::agents::clients::write_private(
        std::path::Path::new(&always_path()),
        text.as_bytes(),
    ) {
        log!("couldn't save the languages always translated: {error}");
    }
}

pub(crate) fn language_name(language: &str) -> String {
    #[cfg(target_os = "macos")]
    if !stand_in() {
        let mut out = [0 as c_char; 128];
        let code = CString::new(language).unwrap_or_default();
        if unsafe { platform::host_language_name(code.as_ptr(), out.as_mut_ptr(), out.len()) } {
            return unsafe { CStr::from_ptr(out.as_ptr()) }
                .to_string_lossy()
                .into_owned();
        }
    }
    let name = match language.split('-').next().unwrap_or_default() {
        "de" => "German",
        "en" => "English",
        "es" => "Spanish",
        "fr" => "French",
        "it" => "Italian",
        "ja" => "Japanese",
        "nl" => "Dutch",
        "pt" => "Portuguese",
        "zh" => "Chinese",
        _ => language,
    };
    name.to_owned()
}

pub(crate) fn translate(tab: u64, from: &str, to: &str) {
    let asked = READS.with_borrow(|reads| {
        (reads.get(&tab)).is_some_and(|read| read.from == from && read.to == to)
    });
    if asked {
        return;
    }
    let request = NEXT_READ.replace(NEXT_READ.get() + 1);
    let read = Read {
        request,
        from: from.to_owned(),
        to: to.to_owned(),
    };
    READS.with_borrow_mut(|reads| reads.insert(tab, read));
    log!("browser: translating {tab} from {from} to {to}");
    bc_safe::tab_translate_read(tab, request);
}

pub(crate) fn use_original(tab: u64) {
    READS.with_borrow_mut(|reads| reads.remove(&tab));
    log!("browser: original {tab}");
    bc_safe::tab_translate_revert(tab);
}

pub(crate) fn open_settings() {
    #[cfg(target_os = "macos")]
    unsafe {
        platform::host_open_translation_settings()
    };
}

fn finish(tab: u64, translation: Translation) {
    log!(
        "browser: translation {tab} {}",
        format!("{translation:?}").to_lowercase()
    );
    update_shells(|shell, cx| shell.set_translation(tab, translation, cx));
}

pub(crate) unsafe extern "C" fn tab_language(
    _: *mut c_void,
    tab: bc::bc_id,
    language: *const c_char,
) {
    let language = match language.is_null() {
        true => String::new(),
        false => unsafe { CStr::from_ptr(language) }
            .to_string_lossy()
            .into_owned(),
    };
    READS.with_borrow_mut(|reads| reads.remove(&tab));
    log!("browser: language {tab} {language}");
    update_shells(|shell, cx| shell.set_page_language(tab, &language, cx));
}

pub(crate) unsafe extern "C" fn tab_translate_texts(
    _: *mut c_void,
    tab: bc::bc_id,
    request: u64,
    texts: *const c_char,
) {
    let Some((from, to)) = READS.with_borrow(|reads| {
        (reads.get(&tab))
            .filter(|read| read.request == request)
            .map(|read| (read.from.clone(), read.to.clone()))
    }) else {
        return;
    };
    if texts.is_null() {
        READS.with_borrow_mut(|reads| reads.remove(&tab));
        return finish(tab, Translation::Failed);
    }
    let texts = unsafe { CStr::from_ptr(texts) }
        .to_string_lossy()
        .into_owned();
    translate_texts(
        &from,
        &to,
        texts,
        Box::new(move |translated| {
            let wanted = READS.with_borrow_mut(|reads| {
                let wanted = reads.get(&tab).is_some_and(|read| read.request == request);
                if wanted {
                    reads.remove(&tab);
                }
                wanted
            });
            if !wanted {
                return;
            }
            match translated {
                Ok(json) => {
                    bc_safe::tab_translate_show(tab, request, &json);
                    finish(tab, Translation::Translated);
                }
                Err(translation) => finish(tab, translation),
            }
        }),
    );
}

type Done = Box<dyn FnOnce(Result<String, Translation>)>;

pub(crate) fn selection(from: &str, to: &str, text: &str, done: Done) {
    let Ok(input) = serde_json::to_string(&[text]) else {
        return done(Err(Translation::Failed));
    };
    translate_texts(
        from,
        to,
        input,
        Box::new(move |result| {
            done(result.and_then(|out| {
                let [translated]: [String; 1] =
                    serde_json::from_str(&out).map_err(|_| Translation::Failed)?;
                if translated.trim().is_empty() {
                    return Err(Translation::Failed);
                }
                Ok(translated)
            }));
        }),
    );
}

fn translate_texts(from: &str, to: &str, texts: String, done: Done) {
    if stand_in() {
        #[cfg(not(feature = "prod"))]
        {
            static FAILED: std::sync::atomic::AtomicBool =
                std::sync::atomic::AtomicBool::new(false);
            if let Ok(why) = std::env::var("BROWSER_TRANSLATE_FAIL_ONCE")
                && !FAILED.swap(true, std::sync::atomic::Ordering::Relaxed)
            {
                return done(Err(if why == "missing" {
                    Translation::Missing
                } else {
                    Translation::Failed
                }));
            }
        }
        let texts: Vec<String> = serde_json::from_str(&texts).unwrap_or_default();
        let marked: Vec<String> = (texts.into_iter())
            .map(|text| match text.is_empty() {
                true => text,
                false => format!("[{to}] {text}"),
            })
            .collect();
        return done(serde_json::to_string(&marked).map_err(|_| Translation::Failed));
    }
    #[cfg(target_os = "macos")]
    {
        let (from, to) = (
            CString::new(from).unwrap_or_default(),
            CString::new(to).unwrap_or_default(),
        );
        let texts = CString::new(texts).unwrap_or_default();
        let context = Box::into_raw(Box::new(done)).cast::<c_void>();
        unsafe {
            platform::host_translate(
                from.as_ptr(),
                to.as_ptr(),
                texts.as_ptr(),
                context,
                translated,
            )
        };
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (from, to, texts);
        done(Err(Translation::Failed));
    }
}

#[cfg(target_os = "macos")]
extern "C" fn translated(context: *mut c_void, status: c_int, texts: *const c_char) {
    let done = unsafe { Box::from_raw(context.cast::<Done>()) };
    let result = match status {
        0 if !texts.is_null() => Ok(unsafe { CStr::from_ptr(texts) }
            .to_string_lossy()
            .into_owned()),
        1 => Err(Translation::Missing),
        _ => Err(Translation::Failed),
    };
    done(result);
}
