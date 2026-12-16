use std::rc::Rc;

use gpui::{Role, Styled, TestAppContext, px};

use crate::foundation::a11y::node;

use super::{Cell, Log, click_key, foreground, key, last_close, list, shown};
use crate::collections::select::{Select, SelectSnapshot};
use crate::foundation::collection::{ItemMeta, Key};
use crate::foundation::dismiss::{By, Close, Why};
use crate::foundation::styling::Primitive;
use crate::test_support::{advance, harness, keys, mark, press};

fn fruit() -> Rc<[ItemMeta]> {
    list(&[
        "#Fresh", "Apple", "Banana", "!Cherry", "-", "#Dried", "Date", "Fig",
    ])
}

fn mounted<'a>(
    cx: &'a mut TestAppContext,
    changes: &Log<Option<Key>>,
    snaps: &Log<SelectSnapshot>,
) -> &'a mut gpui::VisualTestContext {
    let (c, s) = (changes.clone(), snaps.clone());
    let cx = harness(cx, move |_, _| {
        let (c, s) = (c.clone(), s.clone());
        Select::new("fruit")
            .items(fruit())
            .placeholder("Pick a fruit")
            .w(px(220.))
            .on_change(move |value, _, _| c.push(value.clone()))
            .style_root(move |el, snap, _, _| {
                s.push(snap.clone());
                el
            })
    });
    foreground(cx);
    cx
}

#[gpui::test]
fn typing_on_a_closed_select_picks_a_match_without_opening(cx: &mut TestAppContext) {
    let (changes, snaps) = (Log::default(), Log::default());
    let cx = mounted(cx, &changes, &snaps);
    press(cx, "fruit");
    assert!(shown("fruit-popup-surface"));
    keys(cx, "escape");
    assert!(!shown("fruit-popup-surface"));
    assert!(
        snaps.last().unwrap().focused,
        "escape did not hand focus back"
    );
    keys(cx, "d");
    assert_eq!(changes.last(), Some(Some(key("date"))));
    assert!(!shown("fruit-popup-surface"));
    advance(cx, 2000);
    keys(cx, "b");
    assert_eq!(changes.last(), Some(Some(key("banana"))));
    advance(cx, 2000);
    keys(cx, "c");
    assert_eq!(
        changes.len(),
        2,
        "closed type-ahead picked the disabled cherry"
    );
}

#[gpui::test]
fn arrows_open_on_the_current_value_and_enter_chooses_and_returns_focus(cx: &mut TestAppContext) {
    let (changes, snaps) = (Log::default(), Log::default());
    let cx = mounted(cx, &changes, &snaps);
    press(cx, "fruit");
    keys(cx, "escape d");
    keys(cx, "down");
    assert!(shown("fruit-popup-surface"));
    assert_eq!(snaps.last().unwrap().active, Some(key("date")));
    keys(cx, "down");
    assert_eq!(snaps.last().unwrap().active, Some(key("fig")));
    keys(cx, "up up");
    assert_eq!(
        snaps.last().unwrap().active,
        Some(key("banana")),
        "arrows stopped on a group, separator or disabled option"
    );
    keys(cx, "enter");
    assert_eq!(changes.last(), Some(Some(key("banana"))));
    assert!(!shown("fruit-popup-surface"));
    assert_eq!(last_close(cx), Some(Close::new(Why::Chosen, By::Keyboard)));
    assert!(
        snaps.last().unwrap().focused,
        "focus did not return to the trigger"
    );
    keys(cx, "up");
    assert_eq!(snaps.last().unwrap().active, Some(key("banana")));
    keys(cx, "f enter");
    assert_eq!(
        changes.last(),
        Some(Some(key("fig"))),
        "type-ahead while open"
    );
}

#[gpui::test]
fn the_popup_matches_the_trigger_width_and_a_click_chooses(cx: &mut TestAppContext) {
    let changes = Log::<Option<Key>>::default();
    let c = changes.clone();
    let cx = harness(cx, move |_, _| {
        let c = c.clone();
        Select::new("fruit")
            .items(fruit())
            .w(px(220.))
            .max_height(px(120.))
            .on_change(move |value, _, _| c.push(value.clone()))
    });
    foreground(cx);
    press(cx, "fruit");
    advance(cx, 1000);
    let trigger = mark("fruit").bounds;
    let popup = mark("fruit-popup-surface").bounds;
    assert_eq!(popup.size.width, trigger.size.width);
    assert!(
        popup.origin.y >= trigger.bottom(),
        "the popup covered its trigger"
    );
    assert_eq!(mark("fruit-popup-surface").label, "ListBox");
    assert_eq!(mark("fruit-apple").label, "ListBoxOption");
    press(cx, "fruit-cherry");
    assert!(changes.all().is_empty(), "a disabled option was chosen");
    press(cx, "fruit-apple");
    assert_eq!(changes.last(), Some(Some(key("apple"))));
    advance(cx, 1000);
    assert!(!shown("fruit-popup-surface"));
    assert_eq!(last_close(cx).map(|close| close.why), Some(Why::Chosen));
}

#[gpui::test]
fn choosing_an_option_does_not_press_the_control_underneath(cx: &mut TestAppContext) {
    use gpui::{ParentElement, StatefulInteractiveElement, div};

    let hits = Log::<&'static str>::default();
    let log = hits.clone();
    let cx = harness(cx, move |_, _| {
        let (picked, under) = (log.clone(), log.clone());
        div()
            .flex()
            .flex_col()
            .w(px(220.))
            .child(
                Select::new("fruit")
                    .items(fruit())
                    .on_change(move |_, _, _| picked.push("fruit")),
            )
            .child(
                node("under", Role::Button)
                    .h(px(280.))
                    .w_full()
                    .on_click(move |_, _, _| under.push("under")),
            )
    });
    foreground(cx);
    press(cx, "fruit");
    advance(cx, 1000);
    let target = mark("fruit-banana").bounds.center();
    assert!(mark("under").bounds.contains(&target));
    press(cx, "fruit-banana");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits.last(), Some("fruit"));
    advance(cx, 1000);
    assert!(!shown("fruit-popup-surface"));
    press(cx, "under");
    assert_eq!(hits.last(), Some("under"));
}

#[gpui::test]
fn a_controlled_value_shows_what_the_owner_holds(cx: &mut TestAppContext) {
    let owned = Cell::new(Some(key("fig")));
    let asked = Log::<Option<Key>>::default();
    let (o, a) = (owned.clone(), asked.clone());
    let cx = harness(cx, move |_, _| {
        let a = a.clone();
        Select::new("fruit")
            .items(fruit())
            .value(o.get())
            .clearable(true)
            .on_change(move |value, _, _| a.push(value.clone()))
    });
    foreground(cx);
    assert!(shown("fruit-value"));
    press(cx, "fruit");
    press(cx, "fruit-apple");
    assert_eq!(asked.last(), Some(Some(key("apple"))));
    assert_eq!(owned.get(), Some(key("fig")));
    press(cx, "fruit-clear");
    assert_eq!(asked.last(), Some(None));
    assert!(!shown("fruit-popup-surface"), "clearing opened the popup");
}

#[gpui::test]
fn an_uncontrolled_select_clears_to_its_placeholder(cx: &mut TestAppContext) {
    let changes = Log::<Option<Key>>::default();
    let c = changes.clone();
    let cx = harness(cx, move |_, _| {
        let c = c.clone();
        Select::new("fruit")
            .items(fruit())
            .default_value(Some(key("date")))
            .placeholder("Pick")
            .clearable(true)
            .on_change(move |value, _, _| c.push(value.clone()))
    });
    foreground(cx);
    assert!(shown("fruit-value"));
    press(cx, "fruit-clear");
    assert_eq!(changes.last(), Some(None));
    assert!(shown("fruit-placeholder"));
    assert!(!shown("fruit-clear"));
}

#[gpui::test]
fn a_disabled_select_is_a_combo_box_that_never_opens(cx: &mut TestAppContext) {
    let changes = Log::<Option<Key>>::default();
    let c = changes.clone();
    let cx = harness(cx, move |_, _| {
        let c = c.clone();
        Select::new("fruit")
            .items(fruit())
            .disabled(true)
            .on_change(move |value, _, _| c.push(value.clone()))
    });
    foreground(cx);
    assert_eq!(mark("fruit").label, "ComboBox");
    press(cx, "fruit");
    click_key(cx, "space");
    keys(cx, "down a");
    assert!(!shown("fruit-popup-surface"));
    assert!(changes.all().is_empty());
}

fn plain<'a>(
    cx: &'a mut TestAppContext,
    items: Rc<[ItemMeta]>,
    changes: &Log<Option<Key>>,
    snaps: &Log<SelectSnapshot>,
) -> &'a mut gpui::VisualTestContext {
    let (c, s) = (changes.clone(), snaps.clone());
    let cx = harness(cx, move |_, _| {
        let (c, s) = (c.clone(), s.clone());
        Select::new("fruit")
            .items(items.clone())
            .placeholder("Pick a fruit")
            .w(px(220.))
            .on_change(move |value, _, _| c.push(value.clone()))
            .style_root(move |el, snap, _, _| {
                s.push(snap.clone());
                el
            })
    });
    foreground(cx);
    press(cx, "fruit");
    keys(cx, "escape");
    cx
}

fn orchard() -> Rc<[ItemMeta]> {
    list(&[
        "Apple",
        "Banana",
        "Blood Orange",
        "Blueberry",
        "Cherry",
        "!Grape",
        "Lemon",
        "Orange",
    ])
}

#[gpui::test]
fn arrow_up_on_a_closed_select_with_no_value_opens_on_the_first_item(cx: &mut TestAppContext) {
    let (changes, snaps) = (Log::default(), Log::default());
    let cx = plain(cx, orchard(), &changes, &snaps);
    keys(cx, "up");
    assert!(shown("fruit-popup-surface"));
    assert_eq!(snaps.last().unwrap().active, Some(key("apple")));
}

#[gpui::test]
fn home_and_end_on_the_closed_trigger_open_on_the_first_and_last_items(cx: &mut TestAppContext) {
    let (changes, snaps) = (Log::default(), Log::default());
    let cx = plain(cx, orchard(), &changes, &snaps);
    keys(cx, "end");
    assert!(shown("fruit-popup-surface"), "end did not open the list");
    assert_eq!(snaps.last().unwrap().active, Some(key("orange")));
    keys(cx, "escape home");
    assert!(shown("fruit-popup-surface"), "home did not open the list");
    assert_eq!(snaps.last().unwrap().active, Some(key("apple")));
    assert!(changes.all().is_empty(), "opening chose an item");
}

#[gpui::test]
fn a_click_on_the_open_trigger_closes_the_list(cx: &mut TestAppContext) {
    let (changes, snaps) = (Log::default(), Log::default());
    let cx = plain(cx, orchard(), &changes, &snaps);
    press(cx, "fruit");
    assert!(shown("fruit-popup-surface"));
    press(cx, "fruit");
    advance(cx, 1000);
    assert!(!shown("fruit-popup-surface"), "the list reopened");
}

#[gpui::test]
fn space_continues_type_ahead_on_the_closed_trigger_without_opening(cx: &mut TestAppContext) {
    let (changes, snaps) = (Log::default(), Log::default());
    let cx = plain(cx, orchard(), &changes, &snaps);
    keys(cx, "b l o o d space");
    assert_eq!(changes.last(), Some(Some(key("blood orange"))));
    assert!(
        !shown("fruit-popup-surface"),
        "space opened the list mid-search"
    );
    keys(cx, "o");
    assert_eq!(changes.last(), Some(Some(key("blood orange"))));
    advance(cx, 2000);
    keys(cx, "space");
    assert!(shown("fruit-popup-surface"), "a quiet space did not open");
}

#[gpui::test]
fn space_in_the_open_list_keeps_searching_while_typing(cx: &mut TestAppContext) {
    let (changes, snaps) = (Log::default(), Log::default());
    let cx = plain(cx, orchard(), &changes, &snaps);
    keys(cx, "down");
    keys(cx, "b l o o d space");
    assert!(shown("fruit-popup-surface"), "space chose mid-search");
    assert_eq!(snaps.last().unwrap().active, Some(key("blood orange")));
    assert!(changes.all().is_empty());
    advance(cx, 2000);
    keys(cx, "space");
    assert_eq!(changes.last(), Some(Some(key("blood orange"))));
}

#[gpui::test]
fn alt_up_chooses_the_highlighted_item_and_closes(cx: &mut TestAppContext) {
    let (changes, snaps) = (Log::default(), Log::default());
    let cx = plain(cx, orchard(), &changes, &snaps);
    keys(cx, "enter down");
    assert_eq!(snaps.last().unwrap().active, Some(key("banana")));
    keys(cx, "alt-up");
    assert_eq!(changes.last(), Some(Some(key("banana"))));
    assert!(!shown("fruit-popup-surface"));
}

#[gpui::test]
fn the_selected_item_takes_the_highlight_when_the_list_opens_again(cx: &mut TestAppContext) {
    let (changes, snaps) = (Log::default(), Log::default());
    let cx = plain(cx, orchard(), &changes, &snaps);
    keys(cx, "enter end enter");
    assert_eq!(changes.last(), Some(Some(key("orange"))));
    keys(cx, "enter");
    assert_eq!(snaps.last().unwrap().active, Some(key("orange")));
}

fn decorated(
    cx: &mut TestAppContext,
    value: Option<Key>,
    custom: bool,
) -> &mut gpui::VisualTestContext {
    harness(cx, move |_, _| {
        let select = Select::new("fruit")
            .items(fruit())
            .value(value.clone())
            .w(px(220.));
        match custom {
            false => select,
            true => select
                .icon(|snap, _, _| {
                    let id = match snap.open {
                        true => "chevron-open",
                        false => "chevron-shut",
                    };
                    node(id, Role::Image).size(px(8.))
                })
                .check(|item, _, _| {
                    assert!(item.selected);
                    node("tick", Role::Image).size(px(8.))
                }),
        }
    })
}

#[gpui::test]
fn a_custom_icon_follows_the_open_state_and_a_custom_check_marks_the_choice(
    cx: &mut TestAppContext,
) {
    let cx = decorated(cx, Some(key("banana")), true);
    foreground(cx);
    assert!(shown("chevron-shut") && !shown("chevron-open"));
    assert!(shown("fruit-icon"));
    press(cx, "fruit");
    assert!(shown("chevron-open") && !shown("chevron-shut"));
    assert!(shown("tick"), "the selected option drew the custom check");
    let tick = mark("tick").bounds;
    let banana = mark("fruit-banana").bounds;
    assert!(
        banana.contains(&tick.center()),
        "the check sits in its option"
    );
}

#[gpui::test]
fn without_hooks_the_icon_and_check_parts_still_draw(cx: &mut TestAppContext) {
    let cx = decorated(cx, Some(key("banana")), false);
    foreground(cx);
    assert!(shown("fruit-icon") && !shown("chevron-shut"));
    press(cx, "fruit");
    assert!(shown("fruit-banana-check") && !shown("tick"));
    assert!(
        !shown("fruit-apple-check"),
        "only the chosen option is checked"
    );
}
