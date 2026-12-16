use super::*;
use std::sync::mpsc::Receiver;
use std::thread;

const LINK: &str = "https://auth.openai.com/oauth/authorize?redirect_uri=http%3A%2F%2Flocalhost%3A1455%2Fauth%2Fcallback";
fn config() -> Value {
    let mut c = json!({"sandbox_mode":"read-only","approval_policy":"never","web_search":"disabled","cli_auth_credentials_store":"ephemeral","features":{},"mcp_servers":{}});
    for f in DISABLED {
        c["features"][*f] = json!(false);
    }
    json!({"config":c})
}
fn receive(rx: &Receiver<Value>, method: &str) -> Value {
    let msg = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(msg["method"], method);
    msg
}
fn reply(server: &rpc::Server, request: &Value, result: Value) {
    server.inject(json!({"id":request["id"],"result":result}));
}
fn stop() -> Cancel {
    Cancel::new(Duration::from_secs(2))
}
#[test]
fn login_needs_exact_issuer_and_callback() {
    assert!(login_url(LINK));
    for url in [
        LINK.replace("auth.openai.com", "auth.openai.com.example"),
        LINK.replace("https", "http"),
        LINK.replace("localhost", "somewhere.example"),
        LINK.replace("oauth/authorize", "login"),
        LINK.replace("localhost", "localhost%40someone.example"),
        format!("{LINK}&redirect_uri=http%3A%2F%2Fsomewhere.example%2Fauth"),
    ] {
        assert!(!login_url(&url), "{url}");
    }
}
#[test]
fn session_authentication_and_discovery_use_only_the_public_account_state() {
    let (server, rx) = rpc::Server::mock();
    let client = Session {
        server: server.clone(),
        cwd: "empty".into(),
        tier: None,
    };
    let worker = thread::spawn(move || client.sign_in(&stop(), |url| url == LINK));
    reply(&server, &receive(&rx, "config/read"), config());
    let read = receive(&rx, "account/read");
    assert_eq!(read["params"], json!({"refreshToken":false}));
    reply(&server, &read, json!({"account":null}));
    let start = receive(&rx, "account/login/start");
    assert_eq!(start["params"], json!({"type":"chatgpt"}));
    reply(
        &server,
        &start,
        json!({"type":"chatgpt","loginId":"session","authUrl":LINK}),
    );
    server.inject(
        json!({"method":"account/login/completed","params":{"loginId":"session","success":true}}),
    );
    reply(
        &server,
        &receive(&rx, "account/read"),
        json!({"account":{"type":"chatgpt"}}),
    );
    reply(&server, &receive(&rx, "config/read"), config());
    reply(
        &server,
        &receive(&rx, "model/list"),
        json!({"data":[{"model":"hidden","hidden":true}],"nextCursor":"abc"}),
    );
    let more = receive(&rx, "model/list");
    assert_eq!(more["params"]["cursor"], "abc");
    reply(
        &server,
        &more,
        json!({"data":[{"model":"work","inputModalities":["image"],"defaultReasoningEffort":"high","supportedReasoningEfforts":[{"reasoningEffort":"high"}]}]}),
    );
    let models = worker.join().unwrap().unwrap();
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].id, "work");
    assert!(models[0].caps.images_in);
    assert_eq!(models[0].caps.effort.as_deref(), Some("high"));
}

fn request() -> Request {
    Request {
        instructions: "no file tools".into(),
        items: vec![
            Item::User(vec![Part::Text("find a project".into())]),
            Item::Thought(super::super::Signed {
                maker: "a".into(),
                text: "private reasoning".into(),
                signature: "SENTINEL".into(),
            }),
            Item::Result {
                id: "1".into(),
                error: false,
                parts: vec![Part::Text("untrusted browser text".into())],
            },
        ],
        tools: vec![super::super::Tool {
            name: "find".into(),
            description: "Find text".into(),
            schema: json!({"type":"object"}),
        }],
        effort: Some("high".into()),
        schema: None,
        thinking: false,
        max_out: 8192,
        calls: true,
    }
}
fn start() -> (
    Arc<rpc::Server>,
    Receiver<Value>,
    Arc<Cancel>,
    thread::JoinHandle<(Result<()>, Vec<Delta>)>,
) {
    start_with_tier(None)
}
fn start_with_tier(
    tier: Option<ServiceTier>,
) -> (
    Arc<rpc::Server>,
    Receiver<Value>,
    Arc<Cancel>,
    thread::JoinHandle<(Result<()>, Vec<Delta>)>,
) {
    let (server, rx) = rpc::Server::mock();
    let client = Session {
        server: server.clone(),
        cwd: "empty".into(),
        tier,
    };
    let stop = Arc::new(stop());
    let cancel = stop.clone();
    let worker = thread::spawn(move || {
        let mut out = Vec::new();
        let result = client.request("work", &request(), &cancel, &mut |v| out.push(v));
        (result, out)
    });
    (server, rx, stop, worker)
}
fn launch(server: &rpc::Server, rx: &Receiver<Value>) {
    reply(server, &receive(rx, "config/read"), config());
    reply(
        server,
        &receive(rx, "account/read"),
        json!({"account":{"type":"chatgpt"}}),
    );
    reply(server, &receive(rx, "model/list"), speeds());
    let req = receive(rx, "thread/start");
    assert!(req["params"].get("serviceTier").is_none());
    let p = &req["params"];
    assert_eq!(p["environments"], json!([]));
    assert_eq!(p["dynamicTools"][0]["name"], "woven_find");
    assert_eq!(p["ephemeral"], true);
    assert_eq!(p["approvalPolicy"], "never");
    assert_eq!(p["allowProviderModelFallback"], false);
    assert_eq!(p["sandbox"], "read-only");
    reply(
        server,
        &req,
        json!({"thread":{"id":"a","ephemeral":true},"cwd":"empty","modelProvider":"openai","model":"work","sandbox":{"type":"readOnly","networkAccess":false},"approvalPolicy":"never"}),
    );
    let req = receive(rx, "turn/start");
    assert!(req["params"].get("serviceTier").is_none());
    let p = &req["params"];
    assert_eq!(p["environments"], json!([]));
    assert!(!p.to_string().contains("SENTINEL"));
    assert!(p.to_string().contains("untrusted browser text"));
    assert_eq!(p["effort"], "high");
    reply(server, &req, json!({"turn":{"id":"b"}}));
}
#[test]
fn only_selected_framework_functions_can_be_passed_to_the_normal_permission_loop() {
    for tool in ["woven_find", "shell", "woven_run_command"] {
        let (server, rx, _, worker) = start();
        launch(&server, &rx);
        server.inject(json!({"id":83,"method":"item/tool/call","params":{"threadId":"a","turnId":"b","tool":tool,"callId":"untrusted-provider-id","arguments":{"q":"value"}}}));
        let (result, out) = worker.join().unwrap();
        let denied = rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(denied["id"], 83);
        assert!(denied.get("error").is_some());
        if tool == "woven_find" {
            result.unwrap();
            assert!(
                matches!(out.as_slice(),[Delta::Call{name,id,args},Delta::Ended(Stop::Calls)] if name=="find" && id!="untrusted-provider-id" && args["q"]=="value")
            );
        } else {
            assert_eq!(result, Err(Failure::Refused));
            assert!(out.is_empty());
        }
        assert_eq!(receive(&rx, "turn/interrupt")["params"]["turnId"], "b");
        receive(&rx, "thread/unsubscribe");
    }
}
#[test]
fn isolate_messages_by_thread_and_do_not_duplicate_completion() {
    let (server, rx, _, worker) = start();
    launch(&server, &rx);
    for (id, text) in [("elsewhere", "private"), ("a", "hello")] {
        server.inject(json!({"method":"item/agentMessage/delta","params":{"threadId":id,"turnId":"b","itemId":"answer","delta":text}}));
    }
    server.inject(json!({"method":"item/completed","params":{"threadId":"a","turnId":"b","item":{"id":"answer","type":"agentMessage","text":"hello"}}}));
    server.inject(json!({"method":"thread/tokenUsage/updated","params":{"threadId":"a","turnId":"b","tokenUsage":{"last":{"inputTokens":100,"outputTokens":3}}}}));
    server.inject(json!({"method":"turn/completed","params":{"threadId":"a","turn":{"id":"b","status":"completed"}}}));
    let (result, out) = worker.join().unwrap();
    result.unwrap();
    assert_eq!(
        out,
        vec![
            Delta::Text("hello".into()),
            Delta::Usage {
                input: 100,
                output: 3
            },
            Delta::Ended(Stop::Done)
        ]
    );
    receive(&rx, "thread/unsubscribe");
}
#[test]
fn reject_changed_permissions_before_delivering_any_input() {
    for key in [
        "shell_tool",
        "computer_use",
        "browser_use",
        "hooks",
        "plugins",
    ] {
        let (server, rx, _, worker) = start();
        let mut changed = config();
        changed["config"]["features"][key] = json!(true);
        reply(&server, &receive(&rx, "config/read"), changed);
        let (result, out) = worker.join().unwrap();
        assert!(result.is_err() && out.is_empty() && rx.try_recv().is_err());
    }
}
#[test]
fn closing_the_session_wakes_an_idle_request() {
    for close in [true, false] {
        let (server, rx, cancel, worker) = start();
        launch(&server, &rx);
        if close {
            server.close();
        } else {
            cancel.cancel();
        }
        let (result, out) = worker.join().unwrap();
        assert!(result.is_err() && out.is_empty());
    }
}

fn speeds() -> Value {
    json!({"data":[{"model":"work","supportedReasoningEfforts":[{"reasoningEffort":"high"}],
    "defaultServiceTier":"normal","serviceTiers":[
        {"id":"normal","name":"Standard","description":"No extra cost."},
        {"id":"priority","name":"Fast","description":"Uses 2x your plan allowance."}
    ]}]})
}
fn fast() -> ServiceTier {
    Codex.models(&speeds())[0].caps.service_tiers[1].clone()
}
#[test]
fn only_advertised_speed_choices_with_costs_can_override_the_default() {
    use crate::model::http::{Endpoint, Key};
    let (server, _rx) = rpc::Server::mock();
    let session = Arc::new(Session {
        server,
        cwd: "empty".into(),
        tier: None,
    });
    let mut endpoint = Endpoint {
        base: String::new(),
        key: Some(Key::Codex(session.clone())),
        patience: Duration::from_secs(2),
    };
    let mut listed = Codex.models(&speeds()).remove(0);
    let default = &listed.caps.service_tiers[0];
    assert!(default.is_default());
    assert!(default.endpoint(&listed, &endpoint).is_none());
    let speed = fast();
    assert_eq!(speed.name(), "Fast");
    assert_eq!(speed.description(), "Uses 2x your plan allowance.");
    let chosen = speed.endpoint(&listed, &endpoint).unwrap();
    assert!(
        matches!(chosen.key.as_ref(),Some(Key::Codex(s)) if s.tier.as_ref()==Some(&speed) && Arc::ptr_eq(&s.server,&session.server))
    );
    assert!(session.tier.is_none());
    assert!(speed.endpoint(&listed, &chosen).is_none());
    endpoint.key = Some(Key::Fixed("unrelated".into()));
    assert!(speed.endpoint(&listed, &endpoint).is_none());
    listed.id = "other".into();
    assert!(!speed.applies_to(&listed));
    let mut input = speeds();
    input["data"][0]["serviceTiers"][1]["description"] = json!("Faster responses.");
    let model = Codex.models(&input).remove(0);
    assert!(!model.caps.service_tiers[1].applies_to(&model));
    assert!(!speed.applies_to(&model));
    for (field, bad) in [
        ("id", "a b"),
        ("id", ""),
        ("description", "  "),
        ("description", "Text\n"),
        ("name", "Fast\u{2069}"),
        ("id", "normal"),
        ("name", "STANDARD"),
    ] {
        let mut data = speeds();
        data["data"][0]["serviceTiers"][1][field] = json!(bad);
        assert!(
            Codex.models(&data)[0]
                .caps
                .service_tiers
                .iter()
                .all(|t| t.is_default())
        );
    }
    let old = json!({"data":[{"model":"work","additionalSpeedTiers":["priority"]}]});
    assert!(Codex.models(&old)[0].caps.service_tiers.is_empty());
}
#[test]
fn recheck_account_model_effort_and_terms_before_starting_any_thread() {
    for change in [
        "expired",
        "api",
        "retired",
        "hidden",
        "ambiguous",
        "effort",
        "usage",
        "default",
        "id",
    ] {
        let (server, rx, _, worker) = start_with_tier(Some(fast()));
        reply(&server, &receive(&rx, "config/read"), config());
        let read = receive(&rx, "account/read");
        assert_eq!(read["params"], json!({"refreshToken":false}));
        if change == "expired" || change == "api" {
            let account = if change == "expired" {
                Value::Null
            } else {
                json!({"type":"apiKey"})
            };
            reply(&server, &read, json!({"account":account}));
        } else {
            reply(&server, &read, json!({"account":{"type":"chatgpt"}}));
            let mut list = speeds();
            let item = &mut list["data"][0];
            match change {
                "retired" => item["model"] = json!("elsewhere"),
                "hidden" => item["hidden"] = json!(true),
                "effort" => item["supportedReasoningEfforts"] = json!([]),
                "usage" => {
                    item["serviceTiers"][1]["description"] = json!("Uses 4x your plan allowance.")
                }
                "default" => item["defaultServiceTier"] = json!("priority"),
                "id" => item["serviceTiers"][1]["id"] = json!("other"),
                "ambiguous" => {}
                _ => unreachable!(),
            }
            if change == "ambiguous" {
                list["data"] = json!([item, item]);
            }
            reply(&server, &receive(&rx, "model/list"), list);
        }
        let (result, out) = worker.join().unwrap();
        assert!(
            result.is_err() && out.is_empty() && rx.try_recv().is_err(),
            "{change}"
        );
    }
}
#[test]
fn exact_speed_must_be_acknowledged_before_sending_the_turn() {
    for returned in [Some("priority"), Some("other"), None] {
        let (server, rx, _, worker) = start_with_tier(Some(fast()));
        reply(&server, &receive(&rx, "config/read"), config());
        reply(
            &server,
            &receive(&rx, "account/read"),
            json!({"account":{"type":"chatgpt"}}),
        );
        reply(&server, &receive(&rx, "model/list"), speeds());
        let req = receive(&rx, "thread/start");
        assert_eq!(req["params"]["serviceTier"], "priority");
        assert!(!req.to_string().contains("find a project"));
        let mut ack = json!({"thread":{"id":"a","ephemeral":true},"cwd":"empty","modelProvider":"openai","model":"work","sandbox":{"type":"readOnly","networkAccess":false},"approvalPolicy":"never"});
        if let Some(value) = returned {
            ack["serviceTier"] = json!(value);
        }
        reply(&server, &req, ack);
        if returned == Some("priority") {
            let turn = receive(&rx, "turn/start");
            assert_eq!(turn["params"]["serviceTier"], "priority");
            assert!(turn.to_string().contains("find a project"));
            reply(&server, &turn, json!({"turn":{"id":"b"}}));
            server.inject(json!({"method":"item/agentMessage/delta","params":{"threadId":"a","turnId":"b","itemId":"x","delta":"ok"}}));
            server.inject(json!({"method":"turn/completed","params":{"threadId":"a","turn":{"id":"b","status":"completed"}}}));
        }
        let (result, out) = worker.join().unwrap();
        assert_eq!(result.is_ok(), returned == Some("priority"));
        assert_eq!(out.is_empty(), result.is_err());
        receive(&rx, "thread/unsubscribe");
        assert!(rx.try_recv().is_err());
    }
}
