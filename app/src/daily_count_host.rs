use super::*;
use browser::daily_count;

const AFTER_LAUNCH: Duration = Duration::from_secs(30);

#[derive(Default)]
struct Count {
    endpoint: Option<String>,
    ready: bool,
    tried: Option<daily_count::NaiveDate>,
    sending: Option<daily_count::NaiveDate>,
}

thread_local! {
    static COUNT: RefCell<Count> = RefCell::default();
}

pub(crate) fn prepare(given: &[String]) -> Option<String> {
    let named = (cfg!(feature = "prod") && option_env!("APP_REWORK").is_none())
        .then(|| include_str!("../branding/daily-count"));
    let endpoint = daily_count::endpoint(given, named);
    let given_switch = given.iter().any(|arg| arg.starts_with(daily_count::SWITCH));
    let switch = (endpoint.as_ref())
        .filter(|_| !given_switch)
        .map(|url| format!("{}={url}", daily_count::SWITCH));
    COUNT.with_borrow_mut(|count| count.endpoint = endpoint);
    switch
}

pub(crate) fn start(cx: &mut App) {
    if COUNT.with_borrow(|count| count.endpoint.is_none()) {
        log!("browser: daily count none: no server");
        return;
    }
    let after = std::env::var("BROWSER_DAILY_COUNT_AFTER")
        .ok()
        .filter(|_| !cfg!(feature = "prod"))
        .and_then(|seconds| seconds.parse().ok())
        .map_or(AFTER_LAUNCH, Duration::from_secs);
    cx.spawn(async move |cx| {
        cx.background_executor().timer(after).await;
        cx.update(|cx| {
            COUNT.with_borrow_mut(|count| count.ready = true);
            send_if_due(cx);
        });
    })
    .detach();
}

pub(crate) fn became_active(cx: &mut App) {
    if COUNT.with_borrow(|count| count.ready) {
        send_if_due(cx);
    }
}

fn send_if_due(cx: &mut App) {
    let today = daily_count::today();
    let skip = COUNT.with_borrow(|count| {
        count.endpoint.is_none() || count.sending.is_some() || count.tried == Some(today)
    });
    if skip {
        return;
    }
    if !on() {
        log!("browser: daily count not sent: off");
        return;
    }
    let last = std::fs::read_to_string(path(daily_count::LAST))
        .ok()
        .and_then(|text| daily_count::parse(&text));
    let Some(flags) = daily_count::due(last, today) else {
        log!("browser: daily count sent today already");
        return;
    };
    COUNT.with_borrow_mut(|count| {
        count.tried = Some(today);
        count.sending = Some(today);
    });
    let nightly = browser::updates::built(cx) == browser::updates::Track::Nightly;
    let channel = browser::build_info::channel(nightly);
    let version = browser::build_info::VERSION;
    log!(
        "browser: daily count sending first {} weekly {} monthly {}",
        flags.first,
        flags.weekly,
        flags.monthly
    );
    bc_safe::send_daily_count(
        version,
        channel,
        flags.first,
        flags.weekly,
        flags.monthly,
        sent,
    );
}

unsafe extern "C" fn sent(_: *mut c_void, ok: bool) {
    let Some(day) = COUNT.with_borrow_mut(|count| count.sending.take()) else {
        return;
    };
    if ok {
        _ = std::fs::write(path(daily_count::LAST), daily_count::date(day));
    }
}

fn path(name: &str) -> std::path::PathBuf {
    std::path::Path::new(&profile_dir()).join(name)
}

fn dir() -> std::path::PathBuf {
    std::path::PathBuf::from(profile_dir())
}

pub(crate) fn named() -> bool {
    COUNT.with_borrow(|count| count.endpoint.is_some())
}

pub(crate) fn on() -> bool {
    daily_count::on(&dir())
}

pub(crate) fn set_on(on: bool, cx: &mut App) {
    _ = daily_count::answer(&dir(), on);
    log!(
        "browser: daily count switch {}",
        if on { "on" } else { "off" }
    );
    if on {
        became_active(cx);
    }
}
