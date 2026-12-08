use super::*;
use browser::saved_session::{self, Backups, ForCore};
use browser::shell::SidebarBackup;

const WRITE_AFTER: Duration = Duration::from_secs(10);

thread_local! {
    static WAITING: Cell<bool> = const { Cell::new(false) };
    static LISTED: Cell<bool> = const { Cell::new(false) };
}

fn dir() -> PathBuf {
    PathBuf::from(profile_dir())
}

pub(crate) unsafe extern "C" fn session_load(_: *mut c_void) {
    let session = saved_session::take_read();
    let for_core = session.as_ref().map(ForCore::new);
    bc_safe::session_read(for_core.as_ref().map(ForCore::get));
}

pub(crate) unsafe extern "C" fn session_changed(_: *mut c_void) {
    if !WAITING.replace(true) {
        wait();
    }
}

fn wait() {
    let Some(cx) = CX.with_borrow(Clone::clone) else {
        return;
    };
    let executor = cx.background_executor().clone();
    cx.foreground_executor()
        .spawn(async move {
            executor.timer(WRITE_AFTER).await;
            WAITING.set(false);
            bc_safe::session_save(false);
        })
        .detach();
}

pub(crate) unsafe extern "C" fn session_write(
    _: *mut c_void,
    session: *const bc::bc_saved_session,
    now: bool,
) {
    let Some(session) = (unsafe { session.as_ref() }) else {
        return;
    };
    let (session, start) = saved_session::from_core(session);
    let job = saved_session::took(session, start);
    let Some(cx) = CX.with_borrow(Clone::clone).filter(|_| !now) else {
        report(saved_session::write(job, &dir()));
        return;
    };
    let dir = dir();
    let writing = cx
        .background_executor()
        .spawn(async move { saved_session::write(job, &dir) });
    cx.foreground_executor()
        .spawn(async move { report(writing.await) })
        .detach();
}

pub(crate) fn ready(cx: &mut App) {
    if WAITING.get() {
        wait();
    }
    if LISTED.replace(true) {
        return;
    }
    let profiles: Vec<(u64, PathBuf)> = (bc_safe::profiles().into_iter())
        .map(|profile| (profile, PathBuf::from(bc_safe::profile_dir(profile))))
        .filter(|(_, path)| !path.as_os_str().is_empty())
        .collect();
    let listing = cx.background_spawn(async move {
        (profiles.into_iter())
            .filter_map(|(_, path)| {
                let name = path.file_name()?.to_str()?.to_owned();
                Some((name, saved_session::list_backups(&path)))
            })
            .collect::<Backups>()
    });
    cx.spawn(async move |_| report(listing.await)).detach();
}

pub(crate) fn restore_sidebar(window: bc::bc_id, time: u64, cx: &App) {
    cx.foreground_executor()
        .spawn(async move { put_back_sidebar(window, time) })
        .detach();
}

fn put_back_sidebar(window: bc::bc_id, time: u64) {
    let profile = bc_safe::space_profile(bc_safe::window_space(window));
    let path = PathBuf::from(bc_safe::profile_dir(profile));
    let Some(name) = path
        .file_name()
        .and_then(|it| it.to_str())
        .map(str::to_owned)
    else {
        return;
    };
    bc_safe::session_save(true);
    let (sidebar, kept) = saved_session::take_backup(&path, time as i64);
    report(vec![(name.clone(), kept)]);
    let restored = sidebar.is_some_and(|sidebar| {
        bc_safe::window_restore_sidebar(window, ForCore::new(&sidebar).get())
    });
    if !restored {
        log!("browser: sidebar of {name} not restored");
    }
}

fn report(backups: Backups) {
    if backups.is_empty() {
        return;
    }
    let profiles: Vec<(u64, String)> = (bc_safe::profiles().into_iter())
        .map(|profile| (profile, bc_safe::profile_dir(profile)))
        .collect();
    for (name, times) in backups {
        log!("browser: sidebar backups of {name}: {}", times.len());
        let of = |path: &String| std::path::Path::new(path).file_name() == Some(name.as_ref());
        let Some(&(profile, _)) = profiles.iter().find(|(_, path)| of(path)) else {
            continue;
        };
        let listed: Vec<SidebarBackup> = (times.iter())
            .map(|time| SidebarBackup {
                time: *time as u64,
                label: saved_session::label(*time).into(),
            })
            .collect();
        update_app_later(move |cx| {
            update_shells_in(cx, |shell, cx| {
                shell.set_sidebar_backups(profile, listed.clone(), cx)
            })
        });
    }
}
