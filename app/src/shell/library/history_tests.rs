use std::rc::Rc;

use chrono::{Local, NaiveDate, TimeZone};
use gpui::{TestAppContext, VisualTestContext};

use super::{Item, Visited};
use crate::shell::{Command, Section, Shell, recorder::Recorder};

const PROFILE: u64 = 7;

fn at(day: u32, hour: u32) -> f64 {
    let time = NaiveDate::from_ymd_opt(2026, 11, day)
        .and_then(|day| day.and_hms_opt(hour, 0, 0))
        .unwrap();
    Local
        .from_local_datetime(&time)
        .earliest()
        .unwrap()
        .timestamp_millis() as f64
}

fn url(name: &str) -> String {
    format!("https://{name}.example/")
}

fn page(name: &str, visited: f64) -> Visited {
    Visited {
        url: url(name).into(),
        title: name.to_string().into(),
        visited,
    }
}

fn next_frame(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.simulate_next_frame(cx);
    });
    cx.run_until_parked();
}

fn asked(host: &Recorder) -> Vec<(u64, String)> {
    (host.take().into_iter())
        .filter_map(|call| {
            let rest = call.strip_prefix("list history ")?.to_string();
            let mut words = rest.splitn(3, ' ');
            let (profile, request, rest) = (words.next()?, words.next()?, words.next()?);
            Some((request.parse().ok()?, format!("{profile} {rest}")))
        })
        .collect()
}

#[gpui::test]
fn a_private_window_lists_no_history(cx: &mut TestAppContext) {
    let host = Rc::new(Recorder::default());
    let browser = host.clone();
    let (shell, cx) = cx.add_window_view(|_, cx| {
        Shell::private_window(browser, 9, "Private Window".into(), PROFILE, cx)
    });
    shell.update(cx, |shell, cx| {
        shell.run(Command::ViewArchive, "test", cx);
        shell.run(Command::ViewLibrary, "test", cx);
        shell.library_motion = None;
        shell.sidebar_fade = None;
    });
    cx.run_until_parked();
    next_frame(cx);
    next_frame(cx);
    assert!(
        asked(&host).is_empty(),
        "a private window asked for history"
    );
    shell.update(cx, |shell, cx| {
        assert!(!shell.has_section(Section::Archive));
        shell.history_listed(PROFILE, 1, vec![page("mail", at(9, 14))], false, cx);
        let library = shell.library.as_ref().unwrap();
        assert!(library.history.pages.is_empty());
        assert!(
            !library
                .items
                .iter()
                .any(|item| matches!(item, Item::Visit(_)))
        );
    });
}

#[test]
fn clear_history_spans_start_where_they_say() {
    let now = Local
        .from_local_datetime(
            &NaiveDate::from_ymd_opt(2026, 11, 9)
                .unwrap()
                .and_hms_opt(14, 30, 0)
                .unwrap(),
        )
        .earliest()
        .unwrap();
    let micros = |ms: f64| (ms * 1000.) as i64;
    let starts: Vec<Option<i64>> = (0..4)
        .map(|chosen| super::history_list::clear_since(chosen, now))
        .collect();
    assert_eq!(
        starts,
        [
            Some(now.timestamp_micros() - 3_600_000_000),
            Some(micros(at(9, 0))),
            Some(micros(at(8, 0))),
            Some(0)
        ]
    );
}
