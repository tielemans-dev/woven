use super::*;
use browser::agent_history::{self, Past, Sorted};
use browser::broom::{self, Folder, Run};
use browser::shell::Broom;
use gpui::{Entity, Task};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

const FAILED_FOR: Duration = Duration::from_secs(4);

const ASSISTANT: &str = "claude";

thread_local! {
    static SHOWN: RefCell<HashMap<bc::bc_id, Broom>> = RefCell::default();
    static SORTS: RefCell<HashMap<bc::bc_id, bool>> = RefCell::default();
    static RUNNING: RefCell<Option<Sorting>> = const { RefCell::new(None) };
    static FAILED: RefCell<HashMap<bc::bc_id, Task<()>>> = RefCell::default();
    static OFF: RefCell<HashSet<bc::bc_id>> = RefCell::default();
}

struct Sorting {
    window: bc::bc_id,
    space: bc::bc_id,
    run: Arc<Run>,
}

pub(crate) fn shown(window: bc::bc_id) -> Option<Broom> {
    SHOWN.with_borrow(|shown| shown.get(&window).copied())
}

pub(crate) fn space_changed(space: bc::bc_id, cx: &mut App) {
    let shell = WINDOWS.with_borrow(|windows| {
        (windows.iter())
            .filter(|window| window.regular())
            .find_map(|window| {
                (window.shell.upgrade()).filter(|shell| shell.read(cx).space() == space)
            })
    });
    match shell {
        Some(shell) => pass(space, &shell, cx),
        None => _ = SORTS.with_borrow_mut(|sorts| sorts.remove(&space)),
    }
    settle_all(cx);
}

pub(crate) fn window_space_shown(window: bc::bc_id, space: bc::bc_id, cx: &mut App) {
    let Some(shown) = WINDOWS.with_borrow(|windows| {
        (windows.iter())
            .find(|each| each.id == window && each.regular())
            .map(|each| each.shell.clone())
    }) else {
        return settle_all(cx);
    };
    if SORTS.with_borrow(|sorts| !sorts.contains_key(&space))
        && let Some(shell) = shown.upgrade()
    {
        pass(space, &shell, cx);
    }
    settle_all(cx);
}

pub(crate) fn page_counts_changed(cx: &mut App) {
    SORTS.with_borrow_mut(HashMap::clear);
    let shells: Vec<_> = WINDOWS.with_borrow(|windows| {
        (windows.iter())
            .filter(|window| window.regular())
            .filter_map(|window| window.shell.upgrade())
            .collect()
    });
    for shell in shells {
        let space = shell.read(cx).space();
        if SORTS.with_borrow(|sorts| !sorts.contains_key(&space)) {
            pass(space, &shell, cx);
        }
    }
    settle_all(cx);
}

fn makes_today_folders() -> bool {
    cfg!(not(target_os = "windows"))
}

pub(crate) fn can_be(cx: &App) -> bool {
    makes_today_folders()
        && browser::agents::global(cx).is_some_and(|agents| agents.read(cx).sorts())
}

pub(crate) fn agents_changed(cx: &mut App) {
    if !can_be(cx) {
        let ending = RUNNING.with_borrow_mut(Option::take);
        if let Some(sorting) = ending {
            sorting.run.end();
        }
    }
    settle_all(cx);
}

fn pass(space: bc::bc_id, shell: &Entity<Shell>, cx: &App) {
    let sorts = shell.read(cx).broom_sorts(space);
    SORTS.with_borrow_mut(|kept| kept.insert(space, sorts));
}

fn settle_all(cx: &mut App) {
    let sorts = can_be(cx);
    WINDOWS.with_borrow(|windows| {
        for window in windows {
            let Some(shell) = window.shell.upgrade() else {
                continue;
            };
            let space = Some(shell.read(cx).space()).filter(|&space| {
                sorts && window.regular() && shell.read(cx).broom_space(space) && !off(space)
            });
            let now = space.map(|space| answer(window.id, space));
            let was = SHOWN.with_borrow_mut(|shown| match now {
                Some(now) => shown.insert(window.id, now),
                None => shown.remove(&window.id),
            });
            if was != now {
                shell.update(cx, |_, cx| cx.notify());
            }
        }
    });
}

fn off(space: bc::bc_id) -> bool {
    OFF.with_borrow(|off| !off.is_empty() && off.contains(&bc_safe::space_profile(space)))
}

fn answer(window: bc::bc_id, space: bc::bc_id) -> Broom {
    let running = RUNNING.with_borrow(|running| running.as_ref().map(|running| running.space));
    match running {
        Some(sorted) if sorted == space => Broom::Sorting,
        Some(_) => Broom::NothingToSort,
        None if FAILED.with_borrow(|failed| failed.contains_key(&window)) => Broom::Failed,
        None => match SORTS.with_borrow(|sorts| sorts.get(&space).copied()) {
            Some(true) => Broom::Idle,
            _ => Broom::NothingToSort,
        },
    }
}

pub(crate) fn start(window: bc::bc_id, cx: &mut App) {
    if !can_be(cx) || !shown(window).is_some_and(Broom::sorts) {
        return;
    }
    let Some(shell) = WINDOWS.with_borrow(|windows| {
        (windows.iter())
            .find(|each| each.id == window && each.regular())
            .and_then(|each| each.shell.upgrade())
    }) else {
        return;
    };
    let program = browser::agents::global(cx).and_then(|agents| agents.read(cx).sort_program());
    let Some(program) = program else {
        return;
    };
    let space = shell.read(cx).space();
    let (handed, tabs): (Vec<u64>, Vec<broom::Tab>) =
        shell.read(cx).broom_tabs(space).into_iter().unzip();
    let Some(list) = broom::handed(&tabs) else {
        return;
    };
    drop(tabs);
    FAILED.with_borrow_mut(|failed| failed.remove(&window));
    let Ok(run) = Run::new(broom::CAP) else {
        return failed(window, cx);
    };
    let run = Arc::new(run);
    RUNNING.set(Some(Sorting {
        window,
        space,
        run: run.clone(),
    }));
    settle_all(cx);
    let started = browser::usage::now();
    let count = handed.len();
    let answer = cx.background_spawn({
        let run = run.clone();
        async move { run.answer(&program, &list, count) }
    });
    cx.spawn(async move |cx| {
        let answer = answer.await;
        cx.update(|cx| ended(run, handed, answer, started, cx));
    })
    .detach();
}

fn ended(
    run: Arc<Run>,
    handed: Vec<u64>,
    answer: Result<Vec<Folder>, broom::Failed>,
    started: u64,
    cx: &mut App,
) {
    let mine = RUNNING.with_borrow(|running| {
        running
            .as_ref()
            .is_some_and(|running| Arc::ptr_eq(&running.run, &run))
    });
    if !mine {
        return;
    }
    let Some(Sorting { window, space, .. }) = RUNNING.take() else {
        return;
    };
    let shell = WINDOWS.with_borrow(|windows| {
        (windows.iter())
            .find(|each| each.id == window && each.regular())
            .and_then(|each| each.shell.upgrade())
    });
    let given = !matches!(
        answer,
        Err(broom::Failed::NotStarted | broom::Failed::TooOld | broom::Failed::Ended)
    );
    let sorted = match (answer, shell) {
        (Ok(folders), Some(shell)) => shell.update(cx, |shell, cx| {
            shell.sort_into_folders(space, &handed, folders, cx)
        }),
        _ => None,
    };
    if given {
        let (moved, folders) = sorted.unwrap_or_default();
        let sorted = Sorted {
            handed: handed.len(),
            moved,
            folders,
        };
        keep(
            space,
            Past::sort(ASSISTANT, started, browser::usage::now(), sorted),
        );
    }
    match sorted {
        Some(_) => settle_all(cx),
        None => failed(window, cx),
    }
}

fn keep(space: bc::bc_id, past: Past) {
    let profile = bc_safe::space_profile(space);
    if profile == 0 {
        return;
    }
    let kept = agent_history::read(&bar_picks_host::sessions(profile));
    let kept = agent_history::kept(kept, past, browser::usage::now());
    bar_picks_host::set_sessions(profile, &agent_history::write(&kept));
}

fn failed(window: bc::bc_id, cx: &mut App) {
    let timer = cx.spawn(async move |cx| {
        cx.background_executor().timer(FAILED_FOR).await;
        cx.update(|cx| {
            FAILED.with_borrow_mut(|failed| failed.remove(&window));
            settle_all(cx);
        });
    });
    FAILED.with_borrow_mut(|failed| failed.insert(window, timer));
    settle_all(cx);
}

pub(crate) fn window_closed(window: bc::bc_id, cx: &mut App) {
    SHOWN.with_borrow_mut(|shown| shown.remove(&window));
    let timer = FAILED.with_borrow_mut(|failed| failed.remove(&window));
    drop(timer);
    let ending = RUNNING.with_borrow_mut(|running| {
        running
            .take_if(|running| running.window == window)
            .map(|running| running.run)
    });
    if let Some(run) = ending {
        run.end();
        settle_all(cx);
    }
}

pub(crate) fn quitting() {
    if let Some(running) = RUNNING.take() {
        running.run.end();
    }
}
