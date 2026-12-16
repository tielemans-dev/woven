use super::*;
use crate::agents::library::{Edit, Kind, Pick};
use crate::agents::local_access::{Client as Reader, DISABLED, Scope};
use crate::agents::timeline::{Change, History, Period};
use crate::agents::tool_policy::{Decision, Rule};
use crate::local_store::Store;

mod foreground;
mod jobs;
mod memory_services;
#[cfg(unix)]
mod peers;
mod projects;
mod triggers;

#[gpui::test]
fn reviewed_skill_text_stays_disabled_and_bound_to_its_source(cx: &mut TestAppContext) {
    let t = Local::new(cx);
    let source =
        t.a.read_with(cx, |v, cx| v.skill_draft_source(1, None, cx))
            .unwrap();
    let save = |body: &str, cx: &mut TestAppContext| {
        t.a.update(cx, |v, cx| {
            v.save_skill_draft(&source, None, "Plan a walk", "Outdoors", body, cx)
        })
    };
    t.b.front.set(Some(3));
    assert!(save("Plan the route.", cx).is_err());
    t.b.front.set(Some(1));
    assert!(save("API key: placeholder", cx).is_err());
    assert!(save("Unseen\u{202e}steps", cx).is_err());
    assert!(save("   ", cx).is_err());
    save("Plan the route.", cx).unwrap();
    assert!(save("Overwrite it.", cx).is_err());
    t.a.read_with(cx, |v, _| {
        let library = v.library(1).unwrap();
        assert_eq!(library.len(), 1);
        let skill = &library[0].current;
        assert_eq!(skill.body, "Plan the route.");
        assert_eq!(skill.skill.description, "Outdoors");
        assert!(
            skill.skill.disabled && skill.skill.words.is_empty() && skill.skill.sites.is_empty()
        );
        assert!(v.material_options(1, Kind::Skill, "plan a walk").is_empty());
        assert_eq!(v.tasks().count(), 0);
    });
}

#[gpui::test]
fn private_ask_needs_both_settings_and_does_not_authorize_other_clients(cx: &mut TestAppContext) {
    use crate::woven2_settings::Ui2Prefs;
    let t = Local::new(cx);
    t.a.update(cx, |a, cx| {
        a.set_threads(true, cx);
        assert!(!a.private_ask_enabled(cx));
        for (threads, private) in [(true, false), (true, true), (true, false), (false, true)] {
            cx.set_global(Ui2Prefs {
                private_threads: private,
                ..Default::default()
            });
            a.set_threads(threads, cx);
            assert_eq!(a.private_ask_enabled(cx), threads && private);
            assert!(!a.other_apps());
        }
    });
}

struct Local {
    a: Entity<Agents>,
    b: Rc<Made>,
    dir: PathBuf,
}
impl Drop for Local {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Local {
    fn new(cx: &mut TestAppContext) -> Self {
        let dir = std::env::temp_dir().join(format!("local-readers-{}", random_token()));
        std::fs::create_dir(&dir).unwrap();
        let b = Made::with_agent_space();
        b.profiles
            .borrow_mut()
            .extend([(1, "Default"), (3, "Work")]);
        b.front.set(Some(1));
        let a = agents(
            &b,
            &Arc::new(Configs::default()),
            Some(dir.join("Agents")),
            cx,
        );
        a.update(cx, |v, cx| {
            v.set_other_apps(false, cx);
            v.set_threads(false, cx);
        });
        Self { a, b, dir }
    }
    fn grant(&self, scope: Scope, cx: &mut TestAppContext) -> Reader {
        self.a
            .update(cx, |v, cx| {
                v.grant_local(1, "Default", "Review client", scope, cx)
            })
            .unwrap()
    }
    fn save(&self, kind: Kind, name: &str, body: &str, cx: &mut TestAppContext) -> Pick {
        self.a
            .update(cx, |v, cx| {
                v.edit_library(
                    1,
                    "Default",
                    Edit::Save {
                        original: None,
                        kind,
                        name: name.into(),
                        body: body.into(),
                        project: None,
                        memory: String::new(),
                    },
                    cx,
                )
            })
            .unwrap()
            .unwrap()
    }
    fn list(&self, client: &Reader, tool: &str, args: Value, cx: &mut TestAppContext) -> Value {
        let reply = call(&self.a, &client.id, tool, args, cx)
            .try_recv()
            .unwrap();
        assert!(!reply.error, "{}", reply.text);
        serde_json::from_str(&reply.text).unwrap()
    }
    fn one(&self, client: &Reader, cx: &mut TestAppContext) -> super::super::tool_policy::Review {
        self.a.read_with(cx, |v, _| {
            let mut list = v.tool_reviews_in(1, Some(&client.id));
            assert_eq!(list.len(), 1);
            list.pop().unwrap()
        })
    }
}

#[gpui::test]
fn separate_local_scopes_only_return_current_items_and_share_each_body_once(
    cx: &mut TestAppContext,
) {
    let t = Local::new(cx);
    let skill = t.save(Kind::Skill, "Tidy a list", "Write short headings.", cx);
    t.save(Kind::Memory, "A short note", "orange paint sample", cx);
    t.save(Kind::Memory, "USER.md", "private introduction", cx);
    t.save(Kind::Memory, "MEMORY.md", "private briefing", cx);
    let archived = t.save(Kind::Memory, "Hidden note", "old text", cx);
    t.a.update(cx, |v, cx| {
        v.edit_library(1, "Default", Edit::Archive(archived, true), cx)
    })
    .unwrap();
    let reader = t.grant(Scope::Memory, cx);
    let skills = t.grant(Scope::Skills, cx);
    t.a.read_with(cx, |v, _| {
        assert!(!v.threads() && !v.other_apps() && v.listening());
        assert_eq!(v.local_clients(1).len(), 2);
        assert!(v.local_clients(3).is_empty());
    });
    let items = t.list(&reader, "memory_list", json!({}), cx);
    assert_eq!(items["items"].as_array().unwrap().len(), 1);
    assert_eq!(items["items"][0]["name"], "A short note");
    assert!(!items.to_string().contains("orange"));
    assert_eq!(
        items,
        t.list(&reader, "memory_search", json!({"query":"PAINT"}), cx)
    );
    let args = json!({"id":items["items"][0]["id"]});
    for (client, tool) in [
        (&reader, "history_search"),
        (&reader, "skills_list"),
        (&reader, "read_page"),
        (&reader, "memory_write"),
        (&skills, "memory_list"),
    ] {
        let answer = call(&t.a, &client.id, tool, json!({}), cx)
            .try_recv()
            .unwrap();
        assert!(answer.error);
        assert_eq!(answer.text, DISABLED);
    }
    assert!(
        call(&t.a, &reader.id, "memory_list", json!({"extra":"leak"}), cx)
            .try_recv()
            .unwrap()
            .error
    );
    assert!(
        call(&t.a, &reader.id, "memory_search", json!({"query":" "}), cx)
            .try_recv()
            .unwrap()
            .error
    );
    let list = t.list(&skills, "skills_list", json!({}), cx);
    assert!(list.to_string().contains("Tidy a list"));
    t.a.update(cx, |v, cx| {
        v.edit_library(1, "Default", Edit::UseSkill(skill, false), cx)
    })
    .unwrap();
    assert!(
        !t.list(&skills, "skills_list", json!({}), cx)
            .to_string()
            .contains("Tidy a list")
    );
    t.a.update(cx, |v, cx| {
        v.save_rule(Rule::new("*", Decision::Allow).unwrap(), false, cx)
    })
    .unwrap();
    let first = call(&t.a, &reader.id, "memory_read", args.clone(), cx);
    let review = t.one(&reader, cx);
    assert!(review.detail.contains("orange paint sample"));
    assert_eq!(review.source, reader.label());
    assert!(first.try_recv().is_err());
    t.b.front.set(Some(3));
    t.a.update(cx, |v, cx| {
        assert!(v.tool_reviews_in(1, None).is_empty());
        assert!(v.tool_reviews_in(3, None).is_empty());
        v.answer_tool_in(3, review.id, true, cx);
        assert!(!v.revoke_local(3, &reader.id, cx));
    });
    assert!(first.try_recv().is_err());
    assert!(
        call(&t.a, &reader.id, "memory_list", json!({}), cx)
            .try_recv()
            .unwrap()
            .error
    );
    t.b.front.set(Some(1));
    t.a.update(cx, |v, cx| v.answer_tool_in(1, review.id, true, cx));
    let first = first.try_recv().unwrap();
    assert!(!first.error && first.text.contains("orange paint sample"));
    let second = call(&t.a, &reader.id, "memory_read", args.clone(), cx);
    let next = t.one(&reader, cx);
    assert_ne!(review.id, next.id);
    t.a.update(cx, |v, cx| {
        v.answer_tool_in(1, review.id, true, cx);
        v.answer_tool_in(1, next.id, false, cx);
        let all = format!("{:?}", v.inspect_activity("Default"));
        assert!(all.contains("Read a memory") && all.contains("Local client"));
        for leak in [
            "orange",
            "PAINT",
            "A short note",
            "Review client",
            &reader.id,
        ] {
            assert!(!all.contains(leak));
            assert!(v.log.iter().all(|e| !e.agent.contains(leak)
                && !e.site.contains(leak)
                && !e.action.contains(leak)
                && !e.refused.contains(leak)));
        }
        assert!(v.inspect_activity("Work").is_empty());
    });
    assert!(second.try_recv().unwrap().error);
    let pending = call(&t.a, &reader.id, "memory_read", args, cx);
    t.a.update(cx, |v, cx| {
        assert!(v.revoke_local(1, &reader.id, cx));
        assert!(v.tool_reviews(None).is_empty());
        assert!(v.listening());
        v.revoke_local_clients(cx);
        assert!(!v.listening());
        assert!(
            v.inspect_activity("Default")
                .iter()
                .any(|e| e.action == "Ended local client access")
        );
    });
    assert!(pending.try_recv().unwrap().error);
    assert_eq!(
        call(&t.a, &reader.id, "guide", json!({}), cx)
            .try_recv()
            .unwrap()
            .text,
        DISABLED
    );
    assert!(
        std::fs::read_dir(&t.dir)
            .unwrap()
            .flatten()
            .all(|e| !e.file_name().to_string_lossy().contains("grant-"))
    );
}

#[gpui::test]
fn grants_end_on_disable_and_connection_loss_cancels_only_its_read(cx: &mut TestAppContext) {
    let t = Local::new(cx);
    let pick = t.save(Kind::Memory, "Map", "Walk beside the river", cx);
    let reader = t.grant(Scope::Library, cx);
    let id = t.list(&reader, "memory_list", json!({}), cx)["items"][0]["id"].clone();
    let ask = |cx: &mut TestAppContext| call(&t.a, &reader.id, "memory_read", json!({"id":id}), cx);
    let a = ask(cx);
    t.a.update(cx, |v, cx| {
        v.handle(
            Event::Closed {
                agent: reader.id.clone(),
                connection: 2,
            },
            cx,
        );
        assert_eq!(v.tool_reviews(None).len(), 1);
        v.handle(
            Event::Closed {
                agent: reader.id.clone(),
                connection: 1,
            },
            cx,
        );
        assert!(v.tool_reviews(None).is_empty());
    });
    assert!(a.try_recv().unwrap().error);
    let pending = ask(cx);
    let review = t.one(&reader, cx);
    t.a.update(cx, |v, cx| {
        v.edit_library(1, "Default", Edit::Archive(pick, true), cx)
            .unwrap();
        v.answer_tool_in(1, review.id, true, cx);
        v.set_memories(1, "Default", false, cx).unwrap();
        assert!(v.local_clients(1).is_empty());
        assert!(
            v.grant_local(1, "Default", "Client", Scope::Memory, cx)
                .is_err()
        );
        v.set_memories(1, "Default", true, cx).unwrap();
    });
    assert!(pending.try_recv().unwrap().error);
    assert_eq!(ask(cx).try_recv().unwrap().text, DISABLED);
    let next = t.grant(Scope::Memory, cx);
    assert_ne!(next.id, reader.id);
    t.a.update(cx, |v, cx| {
        v.save_rule(Rule::new("memory_list", Decision::Ask).unwrap(), false, cx)
    })
    .unwrap();
    let list = call(&t.a, &next.id, "memory_list", json!({}), cx);
    t.one(&next, cx);
    t.a.update(cx, |v, cx| {
        v.save_rule(Rule::new("memory_list", Decision::Deny).unwrap(), false, cx)
    })
    .unwrap();
    assert!(list.try_recv().unwrap().error);
    assert!(
        call(&t.a, &next.id, "memory_list", json!({}), cx)
            .try_recv()
            .unwrap()
            .error
    );
}

#[gpui::test]
fn timeline_needs_its_own_grant_and_an_unlocked_unpaused_profile(cx: &mut TestAppContext) {
    let t = Local::new(cx);
    let path = t.a.update(cx, |v, cx| {
        assert!(
            v.grant_local(1, "Default", "Timeline", Scope::History, cx)
                .is_err()
        );
        v.local_path("Timeline", "Default").unwrap()
    });
    let (store, _) = Store::open::<History>(
        path,
        "test.history".into(),
        b"sample phrase here".to_vec().into(),
        true,
        None,
    )
    .unwrap();
    let now = chrono::Utc::now().timestamp();
    let book = serde_json::from_value(
        json!({"days":7,"text":true,"next":3,"until":0,"excluded":["private.example"],
        "visits":[{"id":1,"domain":"example.com","at":now,"excerpt":"morning walk"},
                  {"id":2,"domain":"private.example","at":now,"excerpt":"morning meeting"}]}),
    )
    .unwrap();
    t.a.update(cx, |v, cx| {
        v.open_history("Default".into(), store, book, cx)
    })
    .unwrap();
    let reader = t.grant(Scope::History, cx);
    let found = t.list(&reader, "history_search", json!({"query":"morning"}), cx);
    assert_eq!(found["items"].as_array().unwrap().len(), 1);
    assert_eq!(found["items"][0]["site"], "example.com");
    assert!(!found.to_string().contains("morning"));
    assert!(
        call(&t.a, &reader.id, "history_read", json!({"id":"2"}), cx)
            .try_recv()
            .unwrap()
            .error
    );
    let read = call(&t.a, &reader.id, "history_read", json!({"id":"1"}), cx);
    let approval = t.one(&reader, cx);
    assert!(approval.detail.contains("morning walk"));
    t.a.update(cx, |v, cx| v.answer_tool_in(1, approval.id, true, cx));
    assert!(read.try_recv().unwrap().text.contains("morning walk"));
    for sensitive in [true, false] {
        let pending = call(&t.a, &reader.id, "history_read", json!({"id":"1"}), cx);
        let review = t.one(&reader, cx);
        t.a.update(cx, |v, cx| {
            if sensitive {
                v.mark_sensitive("Default", "example.com", true, cx);
            } else {
                v.fence("Default", "example.com", cx).unwrap();
            }
            assert!(v.tool_reviews(None).is_empty());
            v.answer_tool_in(1, review.id, true, cx);
        });
        let result = pending.try_recv().unwrap();
        assert!(result.error && !result.text.contains("morning"));
        assert_eq!(
            t.list(&reader, "history_search", json!({"query":"morning"}), cx)["items"],
            json!([])
        );
        assert!(
            call(&t.a, &reader.id, "history_read", json!({"id":"1"}), cx)
                .try_recv()
                .unwrap()
                .error
        );
        t.a.update(cx, |v, cx| {
            if sensitive {
                v.mark_sensitive("Default", "example.com", false, cx);
            } else {
                v.unfence("Default", "example.com", cx);
            }
        });
    }
    let pending = call(&t.a, &reader.id, "history_read", json!({"id":"1"}), cx);
    t.a.update(cx, |v, cx| {
        v.change_history(1, "Default", Change::Pause(Period::All), cx)
            .unwrap();
        assert!(v.local_clients(1).is_empty());
        assert!(
            v.grant_local(1, "Default", "Timeline", Scope::History, cx)
                .is_err()
        );
        v.change_history(1, "Default", Change::Resume, cx).unwrap();
    });
    assert!(pending.try_recv().unwrap().error);
    assert_eq!(
        call(&t.a, &reader.id, "guide", json!({}), cx)
            .try_recv()
            .unwrap()
            .text,
        DISABLED
    );
    let again = t.grant(Scope::History, cx);
    t.a.update(cx, |v, cx| v.lock_history(cx));
    assert_eq!(
        call(&t.a, &again.id, "guide", json!({}), cx)
            .try_recv()
            .unwrap()
            .text,
        DISABLED
    );
}

#[gpui::test]
fn switching_command_profiles_cancels_pending_reads_and_rejects_stale_handles(
    cx: &mut TestAppContext,
) {
    let t = Local::new(cx);
    let agent = super::Client::Command.id();
    t.b.profile_list
        .borrow_mut()
        .extend([(1, "Default", "Home"), (2, "Work", "Work")]);
    t.b.agent_spaces.borrow_mut().insert(agent.into(), 2);
    t.b.profiles.borrow_mut().push((2, "Default"));
    t.a.update(cx, |v, cx| {
        v.set_other_apps(true, cx);
        v.connect(super::Client::Command, cx);
    });
    cx.run_until_parked();
    t.a.update(cx, |v, cx| {
        assert!(v.set_command_profile(Some("Default"), cx));
        v.save_rule(Rule::new("read_page", Decision::Ask).unwrap(), false, cx)
            .unwrap();
    });
    let pending = call(&t.a, agent, "read_page", json!({"tab":20}), cx);
    t.a.update(cx, |v, cx| {
        assert_eq!(v.tool_reviews(None).len(), 1);
        assert!(v.set_command_profile(Some("Work"), cx));
        assert!(v.tool_reviews(None).is_empty());
        assert_eq!(v.profile_names(agent), "Work");
        assert!(!v.set_command_profile(Some("Deleted"), cx));
        assert_eq!(v.command_profile(), Some("Work"));
    });
    assert!(!matches!(pending.try_recv(),Ok(p) if !p.error));
    let old = call(&t.a, agent, "read_page", json!({"tab":20}), cx)
        .try_recv()
        .unwrap();
    assert!(old.error && old.text.contains("profile"));
    let saved: Value =
        serde_json::from_slice(&std::fs::read(t.dir.join("Agents")).unwrap()).unwrap();
    assert_eq!(saved["command_profile"], "Work");
    t.b.profile_list
        .borrow_mut()
        .retain(|(_, folder, _)| *folder != "Work");
    for tool in ["list_profiles", "list_tabs", "open_tab"] {
        let refused = call(&t.a, agent, tool, json!({}), cx).try_recv().unwrap();
        assert!(
            refused.error && refused.text.contains("profile"),
            "{}",
            refused.text
        );
    }
    t.a.update(cx, |v, cx| {
        assert!(v.set_command_profile(None, cx));
        assert_eq!(v.profile_names(agent), "Home");
    });
}

#[gpui::test]
fn an_expired_grant_is_removed_even_before_the_timed_callback(cx: &mut TestAppContext) {
    let t = Local::new(cx);
    let reader = t.grant(Scope::Memory, cx);
    t.a.update(cx, |v, _| v.local_access.expire(&reader.id));
    let refused = call(&t.a, &reader.id, "guide", json!({}), cx)
        .try_recv()
        .unwrap();
    assert!(refused.error && refused.text == DISABLED);
    t.a.read_with(cx, |v, _| {
        assert!(v.local_clients(1).is_empty() && !v.listening());
        assert!(!v.tokens.lock().unwrap().values().any(|id| *id == reader.id));
        assert!(v.doing.keys().all(|who| !who.starts_with("local-client-")));
    });
}

#[gpui::test]
fn command_removal_is_serialized_with_an_in_flight_repair(cx: &mut TestAppContext) {
    for fail in [false, true] {
        let browser = Made::with_agent_space();
        let configs = Arc::new(Configs::default());
        let client = super::Client::Command;
        let a = agents(&browser, &configs, None, cx);
        a.update(cx, |v, cx| v.connect(client, cx));
        cx.run_until_parked();
        if fail {
            *configs.failing_more.lock().unwrap() = 1;
        }
        a.update(cx, |v, cx| {
            assert!(v.is_connected(client));
            v.connect(client, cx);
            v.disconnect(client, cx);
            v.disconnect(client, cx);
            assert!(!v.may_call(client.id()));
        });
        cx.run_until_parked();
        a.read_with(cx, |v, _| {
            assert!(!v.is_connected(client) && !v.is_pending(client))
        });
        assert_eq!(configs.disconnected.lock().unwrap().len(), 1);
    }
}
