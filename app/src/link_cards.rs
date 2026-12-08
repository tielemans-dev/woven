use super::*;
use browser::bc_safe;
use browser::link_card::blocked;

fn off_path() -> String {
    format!("{}/link-cards-off", profile_dir())
}

pub(crate) fn on() -> bool {
    !std::path::Path::new(&off_path()).exists()
}

thread_local! {
    static PROFILES: RefCell<HashMap<u64, bc::bc_id>> = RefCell::default();
}

pub(crate) fn ask(tab: u64) -> u64 {
    let card = bc_safe::tab_link_card(tab);
    if card != 0 {
        let profile = bc_safe::tab_profile(tab);
        PROFILES.with_borrow_mut(|profiles| {
            profiles.clear();
            profiles.insert(card, profile);
        });
    }
    card
}

pub(crate) fn picture(card: u64, picture: &str, page: &str) -> bool {
    let Some(profile) = PROFILES.with_borrow(|profiles| profiles.get(&card).copied()) else {
        return false;
    };
    let picture = match ad_block_host::blocking_engine() {
        None => Some(picture.to_string()),
        Some(None) => None,
        Some(Some(engine)) => {
            let off_sites = bc_safe::ad_blocking_off_sites(profile);
            blocked::picture_to_ask(Some(&engine), &off_sites, picture, page)
        }
    };
    let Some(picture) = picture else {
        return false;
    };
    let Ok(picture) = CString::new(picture) else {
        return false;
    };
    bc_safe::link_card_picture(card, &picture);
    true
}

pub(crate) fn cancel(card: u64) {
    PROFILES.with_borrow_mut(|profiles| profiles.remove(&card));
    bc_safe::link_card_cancel(card);
}

pub(crate) unsafe extern "C" fn link_card_fetched(
    _: *mut c_void,
    card: u64,
    status: c_int,
    url: *const c_char,
    mime: *const c_char,
    bytes: *const u8,
    size: usize,
) {
    let text = |text: *const c_char| {
        (!text.is_null())
            .then(|| {
                unsafe { CStr::from_ptr(text) }
                    .to_string_lossy()
                    .into_owned()
            })
            .unwrap_or_default()
    };
    let (url, mime) = (text(url), text(mime));
    let bytes = if bytes.is_null() || size == 0 {
        Vec::new()
    } else {
        unsafe { std::slice::from_raw_parts(bytes, size) }.to_vec()
    };
    update_app_later(move |cx| link_target::card_fetched(card, status, url, mime, bytes, cx));
}

const _: () = {
    use browser::link_card::outcome;
    assert!(outcome::PRIVATE == bc::BC_LINK_CARD_PRIVATE);
    assert!(outcome::PROXY == bc::BC_LINK_CARD_PROXY);
    assert!(outcome::REDIRECT == bc::BC_LINK_CARD_REDIRECT);
    assert!(outcome::TOO_BIG == bc::BC_LINK_CARD_TOO_BIG);
};
