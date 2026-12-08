use super::*;
use browser::ad_block::choice::Engine;
use browser::ad_block::lists::{self, Admin, Choices, Fetch, Lists};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

static LISTS: Mutex<Option<Lists>> = Mutex::new(None);
static CHOICES: Mutex<Option<PathBuf>> = Mutex::new(None);
static NEXT_LOOK: Mutex<Option<Instant>> = Mutex::new(None);
static UPDATING: AtomicBool = AtomicBool::new(false);

pub(crate) fn prepare(folder: &Path, spaces: &Path, args: &[&str]) {
    let file = folder.join(lists::CHOICES);
    let (choices, fresh) = Choices::read(&file, spaces);
    if fresh && let Err(error) = choices.keep(&file) {
        log!("browser: ad block choices not kept: {error}");
    }
    *CHOICES.lock().unwrap() = Some(file);
    *LISTS.lock().unwrap() = Some(Lists {
        downloaded: folder.join(lists::DOWNLOADED),
        choices,
        switch_filters: lists::switch_filters(args.iter().copied()),
        ..Lists::default()
    });
}

fn with_lists<T>(change: impl FnOnce(&mut Lists) -> T) -> T {
    change(LISTS.lock().unwrap().get_or_insert_with(Lists::default))
}

fn keep(choices: &Choices) {
    let file = CHOICES.lock().unwrap().clone();
    if let Some(file) = file
        && let Err(error) = choices.keep(&file)
    {
        log!("browser: ad block choices not kept: {error}");
    }
}

fn native() -> bool {
    ad_block_host::launch().engine == Engine::Native
}

pub(crate) unsafe extern "C" fn ad_block_lists(
    _: *mut c_void,
    folder: *const c_char,
    admin: *const c_char,
) -> bool {
    let folder = PathBuf::from(ad_block_host::text(folder));
    let assets = folder.join("assets").join("assets.json");
    let json = std::fs::read_to_string(&assets);
    if let Err(error) = &json {
        log!(
            "browser: uBlock Origin's lists couldn't be read from {}: {error}",
            assets.display()
        );
    }
    let (setup, current, downloaded, carry) = with_lists(|lists| {
        let json = json.as_deref().unwrap_or_default();
        lists.listed = lists::catalog(json, &folder, &lists.downloaded);
        lists.folder = folder;
        lists.admin = Admin::read(&ad_block_host::text(admin));
        let carry = lists.wants_carry();
        (
            lists.setup(),
            lists.to_keep_current(),
            lists.downloaded.clone(),
            carry,
        )
    });
    if !native() {
        return false;
    }
    if let Some(setup) = setup {
        ad_block_host::use_setup(setup);
    }
    let stale = lists::long_out_of_date(&current, &downloaded, SystemTime::now());
    let first = match stale {
        true => lists::FIRST_UPDATE_OF_STALE_LISTS,
        false => lists::FIRST_UPDATE,
    };
    *NEXT_LOOK.lock().unwrap() = Some(Instant::now() + first);
    carry
}

pub(crate) unsafe extern "C" fn ad_block_carried(_: *mut c_void, filters: *const c_char) {
    if filters.is_null() {
        return;
    }
    let filters = ad_block_host::text(filters);
    let carried = with_lists(|lists| {
        lists
            .carry(&filters)
            .then(|| (lists.choices.clone(), lists.setup()))
    });
    if let Some((choices, setup)) = carried {
        keep(&choices);
        if let Some(setup) = setup {
            ad_block_host::use_setup(setup);
        }
    }
}

pub(crate) unsafe extern "C" fn ad_block_choices(
    _: *mut c_void,
    write: bc::bc_writer,
    out: *mut c_void,
) {
    ad_block_host::write_out(&with_lists(|lists| lists.extension()), write, out);
}

pub(crate) fn cookie_notices_hidden() -> bool {
    with_lists(|lists| lists.cookie_notices_hidden())
}

pub(crate) fn set_cookie_notices_hidden(hidden: bool) {
    let (choices, setup) = with_lists(|lists| {
        lists.set_cookie_notices_hidden(hidden);
        (lists.choices.clone(), lists.setup())
    });
    keep(&choices);
    bc_api::give_ad_block_choices();
    if !native() {
        return;
    }
    if let Some(setup) = setup {
        ad_block_host::use_setup(setup);
    }
    if hidden && bc_safe::ad_blocking() {
        look(Instant::now());
    }
}

pub(crate) fn page_started() {
    let now = Instant::now();
    if lists::page_looks(*NEXT_LOOK.lock().unwrap(), now) {
        look(now);
    }
}

fn look(now: Instant) {
    *NEXT_LOOK.lock().unwrap() = Some(now + lists::LOOK_EVERY);
    if UPDATING.swap(true, Ordering::AcqRel) {
        return;
    }
    let (current, downloaded) =
        with_lists(|lists| (lists.to_keep_current(), lists.downloaded.clone()));
    if downloaded.as_os_str().is_empty() {
        UPDATING.store(false, Ordering::Release);
        return;
    }
    std::thread::spawn(move || {
        let due = lists::due(current, &downloaded, SystemTime::now());
        let outcome = lists::update(due, &downloaded, &mut Http::new());
        UPDATING.store(false, Ordering::Release);
        if outcome.updated.is_empty() {
            return;
        }
        let setup = with_lists(|lists| {
            lists.took(&outcome.updated);
            lists.setup()
        });
        if let Some(setup) = setup {
            ad_block_host::use_setup(setup);
        }
    });
}

struct Http(ureq::Agent);

impl Http {
    fn new() -> Http {
        Http(
            ureq::Agent::config_builder()
                .timeout_connect(Some(Duration::from_secs(30)))
                .timeout_recv_response(Some(Duration::from_secs(30)))
                .timeout_per_read(Some(Duration::from_secs(60)))
                .build()
                .into(),
        )
    }
}

impl Fetch for Http {
    fn fetch(&mut self, address: &str) -> Option<Vec<u8>> {
        let response = self.0.get(address).call().ok()?;
        if response.status() != 200 {
            return None;
        }
        let mut body = response.into_body();
        body.with_config().limit(lists::LARGEST).read_to_vec().ok()
    }
}
