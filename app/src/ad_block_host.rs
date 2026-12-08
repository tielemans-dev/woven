use super::*;
use browser::ad_block::choice::{self, Engine, Launch};
use browser::ad_block::{self, Blocker, Setup, Verdict};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, OnceLock};

static LAUNCH: OnceLock<Launch> = OnceLock::new();

pub(crate) fn prepare(given: &[String], profile: &str) -> Launch {
    let chosen = std::fs::read_to_string(std::path::Path::new(profile).join(choice::FILE))
        .ok()
        .and_then(|text| Engine::read(&text));
    *LAUNCH.get_or_init(|| Launch::new(given, chosen, cfg!(feature = "prod")))
}

pub(crate) fn launch() -> Launch {
    LAUNCH
        .get()
        .copied()
        .unwrap_or_else(|| Launch::new(&[], None, true))
}

pub(crate) fn launching() {
    log!("browser: ad blocker {} at launch", launch().engine.word());
}

static BLOCKER: LazyLock<Arc<Blocker>> = LazyLock::new(|| Arc::new(Blocker::new()));

pub(crate) fn blocking_engine() -> Option<Option<Arc<ad_block::Engine>>> {
    let blocks = launch().engine == Engine::Native && bc_safe::ad_blocking();
    blocks.then(|| BLOCKER.loaded())
}

pub(crate) fn picks_filters() -> bool {
    launch().engine == Engine::Native
        && bc_safe::ad_blocking()
        && !bc_safe::ad_block_filters_locked()
}

static CACHE: OnceLock<PathBuf> = OnceLock::new();

pub(crate) fn keep_cache_in(args: &[CString]) {
    let args: Vec<&str> = args.iter().filter_map(|arg| arg.to_str().ok()).collect();
    let folder = (args.iter().rev()).find_map(|arg| arg.strip_prefix("--user-data-dir="));
    if let Some(folder) = folder {
        let cache = PathBuf::from(folder).join("Ad Blocking");
        ad_block_lists::prepare(&cache, &PathBuf::from(folder).join("Spaces.json"), &args);
        _ = CACHE.set(cache);
    }
}

pub(crate) fn use_setup(setup: Setup) {
    BLOCKER.use_setup(setup, CACHE.get().cloned());
}

pub(crate) fn text(text: *const c_char) -> String {
    match text.is_null() {
        true => String::new(),
        false => unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned(),
    }
}

pub(crate) unsafe extern "C" fn ad_block_use(
    _: *mut c_void,
    folder: *const c_char,
    lists: *const c_char,
    filters: *const c_char,
) {
    let setup = Setup {
        folder: text(folder).into(),
        lists: (text(lists).lines())
            .filter(|line| !line.is_empty())
            .map(PathBuf::from)
            .collect(),
        filters: text(filters),
    };
    use_setup(setup);
}

pub(crate) unsafe extern "C" fn ad_block_request(
    _: *mut c_void,
    url: *const c_char,
    source_url: *const c_char,
    kind: *const c_char,
    write: bc::bc_writer,
    out: *mut c_void,
) -> c_int {
    let Some(engine) = BLOCKER.engine() else {
        return bc::BC_AD_BLOCK_ALLOW as c_int;
    };
    let answer = |code: u32, text: &str| {
        write_out(text, write, out);
        code as c_int
    };
    let (url, kind) = (text(url), text(kind));
    match ad_block::check(&engine, &url, &text(source_url), &kind) {
        Verdict::Allow => bc::BC_AD_BLOCK_ALLOW as c_int,
        Verdict::Block => {
            match kind == "popup" {
                true => browser::log!("browser: ad block closed a pop-up at {url}"),
                false => browser::log!("browser: ad block blocked {url}"),
            }
            bc::BC_AD_BLOCK_BLOCK as c_int
        }
        Verdict::Redirect(stand_in) => answer(bc::BC_AD_BLOCK_REDIRECT, &stand_in),
        Verdict::Rewrite(url) => answer(bc::BC_AD_BLOCK_REWRITE, &url),
        Verdict::AtResponse(names) => answer(bc::BC_AD_BLOCK_AT_RESPONSE, &names.join("\n")),
    }
}

pub(crate) unsafe extern "C" fn ad_block_response(
    _: *mut c_void,
    url: *const c_char,
    source_url: *const c_char,
    kind: *const c_char,
    method: *const c_char,
    headers: *const c_char,
) -> c_int {
    let Some(engine) = BLOCKER.engine() else {
        return bc::BC_AD_BLOCK_ALLOW as c_int;
    };
    let (url, source, kind) = (text(url), text(source_url), text(kind));
    match ad_block::at_response(&engine, &url, &source, &kind, &text(method), &text(headers)) {
        true => bc::BC_AD_BLOCK_BLOCK as c_int,
        false => bc::BC_AD_BLOCK_ALLOW as c_int,
    }
}

pub(crate) fn write_out(answer: &str, write: bc::bc_writer, out: *mut c_void) {
    if let Some(write) = write {
        unsafe { write(out, answer.as_ptr().cast(), answer.len()) };
    }
}

pub(crate) unsafe extern "C" fn ad_block_page(
    _: *mut c_void,
    url: *const c_char,
    write: bc::bc_writer,
    out: *mut c_void,
) {
    ad_block_lists::page_started();
    if let Some(engine) = BLOCKER.engine() {
        write_out(&ad_block::page(&engine, &text(url)), write, out);
    }
}

pub(crate) unsafe extern "C" fn ad_block_hide(
    _: *mut c_void,
    classes: *const c_char,
    ids: *const c_char,
    exceptions: *const c_char,
    write: bc::bc_writer,
    out: *mut c_void,
) {
    let Some(engine) = BLOCKER.engine() else {
        return;
    };
    let strings = |json| serde_json::from_str::<Vec<String>>(&text(json)).unwrap_or_default();
    let answer = ad_block::hide(
        &engine,
        &strings(classes),
        &strings(ids),
        &strings(exceptions),
    );
    write_out(&answer, write, out);
}
