use super::*;

use browser::recent::{Answer, List, Row};

thread_local! {
    static ASKED: RefCell<HashMap<bc::bc_id, bc::bc_id>> = RefCell::default();
}

pub(crate) fn fetch(window: bc::bc_id, tab: bc::bc_id) {
    ASKED.with_borrow_mut(|asked| asked.insert(tab, window));
    bc_safe::tab_recent_fetch(tab);
}

pub(crate) unsafe extern "C" fn tab_recent_answered(
    _: *mut c_void,
    tab: bc::bc_id,
    answer: c_int,
    answered: i64,
    items: *const bc::bc_live_item,
    count: usize,
) {
    let answer = match answer as u32 {
        bc::BC_LIVE_ANSWERED => {
            let items = if items.is_null() {
                &[][..]
            } else {
                unsafe { std::slice::from_raw_parts(items, count) }
            };
            let text = |text: *const c_char| -> SharedString {
                if text.is_null() {
                    return SharedString::default();
                }
                unsafe { CStr::from_ptr(text) }
                    .to_string_lossy()
                    .into_owned()
                    .into()
            };
            let rows = (items.iter())
                .map(|item| Row {
                    list: if item.list as u32 == bc::BC_LIVE_REVIEW_REQUESTS {
                        List::Review
                    } else {
                        List::Created
                    },
                    repo: text(item.repo),
                    number: u64::from(item.number),
                    title: text(item.title),
                    draft: item.state as u32 == bc::BC_LIVE_DRAFT,
                })
                .collect();
            Answer::Rows {
                rows,
                answered: answered as f64,
            }
        }
        bc::BC_LIVE_SIGNED_OUT => Answer::SignedOut,
        _ => Answer::Failed,
    };
    let Some(window) = ASKED.with_borrow_mut(|asked| asked.remove(&tab)) else {
        return;
    };
    update_app_later(move |cx| {
        update_window_in(window, cx, |shell, cx| {
            shell.recent_answered(tab, answer, cx)
        });
    });
}
