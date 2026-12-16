use std::collections::{HashSet, VecDeque};

use super::*;

const CORE_LETS_GO: bool = true;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Place {
    Agents,
    Users,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Call {
    HandOff,
    Ask,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct World {
    tab: Place,
    unheard: bool,
    core_held: bool,
    acting: bool,
    life: Life,
    timer: bool,
    waiting: Option<Call>,
}

impl World {
    fn start() -> World {
        World {
            tab: Place::Agents,
            unheard: false,
            core_held: false,
            acting: false,
            life: Life::Free,
            timer: false,
            waiting: None,
        }
    }

    fn may_act(&self) -> bool {
        self.tab == Place::Agents && !self.core_held
    }

    fn app(&mut self, event: Event) -> Actions {
        let before = self.life;
        let (life, actions) = step(before, event);
        let answered = actions.has(Actions::ANSWER) || actions.has(Actions::DROP);
        if answered {
            assert!(
                self.waiting.take().is_some(),
                "{event:?} answered a call when none waited, from {before:?}"
            );
        }
        if before.waits() && !life.waits() {
            assert!(
                answered,
                "{event:?} ended a wait without answering its call"
            );
        }
        let left =
            before != Life::Free && (life == Life::Free || (before.waits() && !life.waits()));
        let noted_elsewhere = matches!(
            event,
            Event::Stop { .. } | Event::Gone { .. } | Event::Returned | Event::GivenBack { .. }
        );
        if left && !noted_elsewhere {
            assert!(
                actions.has(Actions::NOTE) && !event.way().is_empty(),
                "{event:?} let the tab go from {before:?} without a log entry saying how"
            );
        }
        if actions.has(Actions::HAND_BACK) {
            self.core_held = false;
        }
        if actions.has(Actions::TIMER) {
            self.timer = true;
        }
        if life == Life::Free {
            self.timer = false;
        }
        self.life = life;
        actions
    }

    fn next(&self) -> Vec<(&'static str, World)> {
        let mut next = Vec::new();
        let mut go = |name: &'static str, change: &dyn Fn(&mut World)| {
            let mut world = self.clone();
            change(&mut world);
            next.push((name, world));
        };
        if self.may_act() && !self.acting {
            go("A acts", &|w| w.acting = true);
        }
        if self.acting {
            go("A's action finishes", &|w| {
                let users = w.core_held || w.tab != Place::Agents;
                assert!(
                    !users || !CORE_LETS_GO,
                    "an action of A's finished on a tab that's the user's: {w:?}"
                );
                w.acting = false;
            });
        }
        if self.may_act() {
            go("A hands off", &|w| {
                w.core_held = true;
                if CORE_LETS_GO {
                    w.acting = false;
                }
                if w.app(Event::HandOff).has(Actions::TIMER) {
                    w.waiting = Some(Call::HandOff);
                }
            });
        }
        if self.may_act() {
            go("the user takes over", &|w| {
                w.core_held = true;
                w.acting = false;
                w.app(Event::Take);
            });
            go("the page asks for a passkey", &|w| {
                w.core_held = true;
                w.acting = false;
                w.app(Event::Passkey);
            });
        }
        if self.tab == Place::Agents {
            go("A asks for it back", &|w| {
                let actions = w.app(Event::Ask { holder: true });
                let refused = actions.has(Actions::NOT_HELD) || actions.has(Actions::WAITING);
                if !refused {
                    assert_eq!(w.life, Life::Asked, "an ask neither refused nor waiting");
                    w.waiting = Some(Call::Ask);
                }
            });
        }
        go("B asks for it", &|w| {
            let before = w.clone();
            let actions = w.app(Event::Ask { holder: false });
            assert!(actions.has(Actions::NOT_HELD), "B's ask wasn't refused");
            assert_eq!(*w, before, "B's ask changed the tab");
        });
        if self.life != Life::Free {
            go("the user replies", &|w| _ = w.app(Event::HandBack));
        }
        if self.core_held && self.tab == Place::Agents {
            go("the page moves on", &|w| {
                let handed_off = w.life == Life::HandedOff;
                w.app(Event::MovedOn);
                assert!(
                    !handed_off || (w.life == Life::Free && !w.core_held),
                    "the page moved on and the hand-off didn't end"
                );
            });
        }
        if self.life == Life::Asked {
            go("the user keeps it", &|w| _ = w.app(Event::Keep));
        }
        if self.life != Life::Free {
            go("the user says Not Now", &|w| _ = w.app(Event::NotNow));
        }
        if self.timer {
            go("the handoff's 15 minutes pass", &|w| {
                w.timer = false;
                let handed_off = w.life == Life::HandedOff;
                w.app(Event::Timer);
                assert!(
                    !handed_off || w.waiting.is_none(),
                    "the 15 minutes passed and the handoff still waits"
                );
            });
        }
        go("the user stops A", &|w| {
            w.app(Event::Stop { holder: true });
            w.acting = false;
        });
        go("A goes", &|w| {
            w.app(Event::Gone { holder: true });
            w.acting = false;
        });
        for (name, event) in [
            ("the user stops B", Event::Stop { holder: false }),
            ("B goes", Event::Gone { holder: false }),
        ] {
            go(name, &|w| {
                let before = w.clone();
                w.app(event);
                assert_eq!(*w, before, "{event:?} for B changed A's tab");
            });
        }
        if self.tab == Place::Agents {
            go("the tab closes", &|w| {
                (w.tab, w.unheard, w.acting) = (Place::Closed, true, false);
            });
            go("the user moves it to their Space", &|w| {
                (w.tab, w.unheard) = (Place::Users, true);
                if CORE_LETS_GO {
                    w.acting = false;
                }
            });
        }
        if self.tab == Place::Agents && !self.unheard {
            let returns = [
                ("the user returns it to their tabs", Event::Returned),
                (
                    "it goes back as its thread stops being under way",
                    Event::GivenBack { stopped: true },
                ),
                (
                    "it goes back with no return of the user's",
                    Event::GivenBack { stopped: false },
                ),
            ];
            for (how, event) in returns {
                go(how, &|w| {
                    w.app(event);
                    assert_eq!(w.waiting, None, "a return left a call waiting");
                    (w.tab, w.unheard, w.acting) = (Place::Users, true, false);
                });
            }
        }
        if self.tab != Place::Agents {
            go("the app hears where it went", &|w| {
                w.unheard = false;
                w.app(match w.tab {
                    Place::Closed => Event::Closed,
                    _ => Event::Moved,
                });
            });
        }
        next
    }

    fn check(&self) {
        assert_eq!(
            self.waiting.is_some(),
            self.life.waits(),
            "a call waits exactly while the app's hold says one does"
        );
        if self.waiting == Some(Call::HandOff) {
            assert_eq!(
                self.life,
                Life::HandedOff,
                "a handoff's call waits as a handoff"
            );
        }
        if self.unheard {
            return;
        }
        match self.tab {
            Place::Agents => assert_eq!(
                self.life != Life::Free,
                self.core_held,
                "the app and the core disagree on whether the user holds A's tab"
            ),
            Place::Closed | Place::Users => {
                assert_eq!(
                    self.life,
                    Life::Free,
                    "a hold outlived its tab in A's Space"
                );
            }
        }
        if self.tab == Place::Closed {
            assert!(!self.core_held, "the core holds a tab that closed");
        }
    }

    fn settled(&self) -> World {
        let mut world = self.clone();
        if world.unheard {
            world = world.after("the app hears where it went");
        }
        if world.acting {
            world = world.after("A's action finishes");
        }
        if world.timer {
            world = world.after("the handoff's 15 minutes pass");
        }
        if world.life != Life::Free {
            world = world.after("the user replies");
        }
        world
    }

    fn after(&self, name: &str) -> World {
        let next = self.next().into_iter().find(|(each, _)| *each == name);
        next.unwrap_or_else(|| panic!("{name} can't happen in {self:?}"))
            .1
    }
}

#[test]
fn every_order_of_events_around_an_agents_tab_answers_each_call_once_and_keeps_both_copies_agreed()
{
    let mut seen = HashSet::from([World::start()]);
    let mut queue = VecDeque::from([World::start()]);
    let mut lives = HashSet::new();
    let mut owed = false;
    while let Some(world) = queue.pop_front() {
        world.check();
        lives.insert(world.life);
        let settled = world.settled();
        settled.check();
        assert_eq!(
            (settled.life, settled.waiting, settled.timer),
            (Life::Free, None, false),
            "from {world:?}, the tab didn't settle back to A with every call answered"
        );
        for (name, next) in world.next() {
            if name == "A's action finishes" && (world.core_held || world.tab != Place::Agents) {
                owed = true;
            }
            if seen.insert(next.clone()) {
                queue.push_back(next);
            }
        }
    }
    let all = [Life::Free, Life::Held, Life::HandedOff, Life::Asked];
    assert!(
        all.iter().all(|life| lives.contains(life)),
        "reached only {lives:?}"
    );
    assert_eq!(
        owed, !CORE_LETS_GO,
        "#2601's order and CORE_LETS_GO disagree"
    );
}
