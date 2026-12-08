use super::*;

const SHOWN_FOR: Duration = Duration::from_secs(2);

fn off_path() -> String {
    format!("{}/sign-in-close-off", profile_dir())
}

pub(crate) fn sign_in_close() -> bool {
    !std::path::Path::new(&off_path()).exists()
}

pub(crate) fn set_sign_in_close(on: bool, cx: &mut App) {
    let path = off_path();
    _ = if on {
        std::fs::remove_file(path)
    } else {
        std::fs::write(path, "")
    };
    if !on {
        for window in
            LINK_TABS.with_borrow(|tabs| tabs.values().map(|l| l.window).collect::<Vec<_>>())
        {
            update_window_in(window, cx, |shell, cx| shell.set_little_closing(false, cx));
        }
    }
}

struct LinkTab {
    window: bc::bc_id,
    loaded: String,
}

thread_local! {
    static LINK_TABS: RefCell<HashMap<u64, LinkTab>> = RefCell::default();
}

pub(crate) fn link_tab_opened(window: bc::bc_id, tab: u64) {
    LINK_TABS.with_borrow_mut(|tabs| {
        tabs.insert(
            tab,
            LinkTab {
                window,
                loaded: String::new(),
            },
        )
    });
}

pub(crate) fn link_tab_left(tab: u64) {
    LINK_TABS.with_borrow_mut(|tabs| tabs.remove(&tab));
}

pub(crate) fn tab_loaded(tab: u64, url: &str, cx: &mut App) {
    let before = LINK_TABS.with_borrow_mut(|tabs| {
        tabs.get_mut(&tab).map(|link| {
            (
                link.window,
                std::mem::replace(&mut link.loaded, url.to_string()),
            )
        })
    });
    let Some((window, before)) = before else {
        return;
    };
    let signed_in = sign_in_done(&before, url);
    if signed_in {
        log!("browser: tab {tab} page forgotten");
        bc_safe::tab_forget_page(tab);
    }
    let done = sign_in_close() && signed_in;
    update_window_in(window, cx, |shell, cx| shell.set_little_closing(done, cx));
    if !done {
        return;
    }
    log!("browser: little window {window} sign-in done");
    let url = url.to_string();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(SHOWN_FOR).await;
        let still = LINK_TABS.with_borrow(|tabs| tabs.get(&tab).is_some_and(|l| l.loaded == url));
        let open = WINDOWS.with_borrow(|windows| windows.iter().any(|w| w.id == window));
        if still && open && sign_in_close() {
            log!("browser: little window {window} closed after its sign-in");
            bc_safe::window_close(window);
        }
    })
    .detach();
}

pub(crate) fn tab_closed(tab: u64) {
    LINK_TABS.with_borrow_mut(|tabs| tabs.remove(&tab));
}

pub(crate) fn sign_in_done(before: &str, url: &str) -> bool {
    let (Some(from), Some(to)) = (host(before), host(url)) else {
        return false;
    };
    let keys = query_keys(url);
    loopback(to) && from != to && keys.contains(&"code") && !keys.contains(&"error")
}

fn host(url: &str) -> Option<&str> {
    let rest = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = match authority.strip_prefix('[') {
        Some(v6) => &authority[..v6.find(']')? + 2],
        None => authority.split(':').next()?,
    };
    (!host.is_empty()).then_some(host)
}

fn loopback(host: &str) -> bool {
    host == "localhost" || host == "[::1]" || host.starts_with("127.")
}

fn query_keys(url: &str) -> Vec<&str> {
    let url = url.split('#').next().unwrap_or(url);
    let Some((_, query)) = url.split_once('?') else {
        return Vec::new();
    };
    query
        .split('&')
        .map(|pair| pair.split('=').next().unwrap_or(pair))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::sign_in_done;

    const PROVIDER: &str = "https://accounts.example.com/o/authorize?client_id=cli";

    #[test]
    fn a_redirect_onto_loopback_with_a_code_ends_a_sign_in() {
        for callback in [
            "http://localhost:54545/callback?code=abc&state=x",
            "http://127.0.0.1:8080/?state=x&code=abc",
            "http://[::1]:9000/oauth?code=abc#done",
        ] {
            assert!(sign_in_done(PROVIDER, callback), "{callback}");
        }
    }

    #[test]
    fn an_error_stays_open_even_with_a_code() {
        let failed = "http://localhost:54545/callback?error=access_denied";
        assert!(!sign_in_done(PROVIDER, failed));
        let both = "http://localhost:54545/callback?code=abc&error=x";
        assert!(!sign_in_done(PROVIDER, both));
    }

    #[test]
    fn only_loopback_callbacks_with_a_code_from_another_site_count() {
        let site = "https://example.com/callback?code=abc";
        assert!(!sign_in_done(PROVIDER, site));
        for url in [
            "http://localhost:54545/callback",
            "http://localhost:54545/callback#code=abc",
            "http://localhost:54545/callback?codes=abc",
        ] {
            assert!(!sign_in_done(PROVIDER, url), "{url}");
        }
        assert!(!sign_in_done("", "http://localhost:1/cb?code=abc"));
        assert!(!sign_in_done(
            "http://localhost:1/start",
            "http://localhost:1/cb?code=abc"
        ));
        assert!(sign_in_done(
            "http://localhost:1/sign-in",
            "http://127.0.0.1:1/cb?code=abc"
        ));
    }
}
