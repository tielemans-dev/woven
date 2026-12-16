use super::*;
use crate::agents::task::COMMAND_IDLE;

const SHELL: (u64, &str) = (server::CONVERSATIONS + 37, "Example terminal");

#[gpui::test]
fn the_command_is_temporary_by_default_and_expires_from_its_last_answer(cx: &mut TestAppContext) {
    let (a, _) = typing(cx);
    assert!(!a.read_with(cx, |v, _| v.save_command_tasks()));
    typed(&a, SHELL, 21, "snapshot", json!({"tab":20}), cx);
    let first = cards(&a, cx)[0].agent.clone();
    cx.executor().advance_clock(Duration::from_secs(899));
    assert_eq!(cards(&a, cx)[0].dot, Dot::Working);
    typed(&a, SHELL, 22, "read_page", json!({"tab":20}), cx);
    cx.executor().advance_clock(Duration::from_secs(1));
    assert_eq!(cards(&a, cx)[0].agent, first);
    cx.executor().advance_clock(Duration::from_secs(899));
    assert!(cards(&a, cx).is_empty());
    assert!(a.update(cx, |v, cx| v.take_ended(cx)).is_empty());
    assert!(!a.read_with(cx, |v, _| v.is_live(Client::Command)));
}

#[gpui::test]
fn a_done_session_is_temporary_even_if_saving_is_enabled_later(cx: &mut TestAppContext) {
    let (a, _) = typing(cx);
    typed(&a, SHELL, 21, "snapshot", json!({"tab":20}), cx);
    a.update(cx, |v, cx| v.set_save_command_tasks(true, cx));
    typed(&a, SHELL, 22, "done", json!({}), cx);
    assert_eq!(cards(&a, cx)[0].dot, Dot::Done);
    assert!(a.update(cx, |v, cx| v.take_ended(cx)).is_empty());
    cx.executor()
        .advance_clock(COMMAND_IDLE + Duration::from_secs(1));
    assert!(cards(&a, cx).is_empty());
    typed(&a, SHELL, 23, "snapshot", json!({"tab":21}), cx);
    a.update(cx, |v, cx| v.set_save_command_tasks(false, cx));
    typed(&a, SHELL, 24, "done", json!({}), cx);
    cx.executor()
        .advance_clock(COMMAND_IDLE + Duration::from_secs(1));
    assert_eq!(cards(&a, cx).len(), 1);
    assert_eq!(a.update(cx, |v, cx| v.take_ended(cx)).len(), 1);
}

#[gpui::test]
fn awaiting_an_answer_holds_the_session_until_the_user_stops_it(cx: &mut TestAppContext) {
    let (a, _) = typing(cx);
    let agent = Client::Command.id();
    hello_on(&a, agent, SHELL.0, SHELL.1, cx);
    let (reply, _answer) = mpsc::channel();
    a.update(cx, |v, cx| {
        v.handle(
            Event::Call(Call {
                id: 21,
                agent: agent.into(),
                connection: SHELL.0,
                tool: "snapshot".into(),
                arguments: json!({"tab":20}),
                reply,
                at: std::time::Instant::now(),
            }),
            cx,
        )
    });
    cx.executor().advance_clock(COMMAND_IDLE * 2);
    let card = cards(&a, cx).remove(0);
    assert_eq!(card.dot, Dot::Working);
    a.update(cx, |v, cx| v.stop_task(&card.agent, cx));
    assert_ne!(cards(&a, cx)[0].dot, Dot::Working);
    cx.executor()
        .advance_clock(COMMAND_IDLE + Duration::from_secs(1));
    assert!(cards(&a, cx).is_empty());
    assert!(a.update(cx, |v, cx| v.take_ended(cx)).is_empty());
}
