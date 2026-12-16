use super::*;
use std::sync::mpsc::{self, Receiver};

pub fn stand() -> (Arc<Session>, Vec<Listed>, Receiver<Value>) {
    let list = json!({"data":[
        {"model":"plain","displayName":"Paper","supportedReasoningEfforts":[{"reasoningEffort":"high"},{"reasoningEffort":"low"}],
            "defaultServiceTier":"normal","serviceTiers":[
                {"id":"normal","name":"Standard","description":"No extra cost."},
                {"id":"priority","name":"Fast","description":"Uses 2x your plan allowance."},
                {"id":"unknown","name":"Instant","description":"Faster responses."}]},
        {"model":"other","displayName":"Pencil"}
    ]});
    let models = Codex.models(&list);
    let (observed, sent) = mpsc::channel();
    let (server, rx) = rpc::Server::mock();
    let mock = Arc::downgrade(&server);
    std::thread::spawn(move || {
        let mut settings = json!({"sandbox_mode":"read-only","approval_policy":"never","web_search":"disabled","cli_auth_credentials_store":"ephemeral","features":{},"mcp_servers":{}});
        for feature in DISABLED {
            settings["features"][*feature] = json!(false);
        }
        for msg in rx {
            let Some(server) = mock.upgrade() else {
                break;
            };
            let params = &msg["params"];
            let answer = |result: Value| server.inject(json!({"id":msg["id"],"result":result}));
            match msg["method"].as_str() {
                Some("config/read") => answer(json!({"config":settings})),
                Some("account/read") => answer(json!({"account":{"type":"chatgpt"}})),
                Some("model/list") => answer(list.clone()),
                Some("thread/start") => answer(json!({
                    "thread":{"id":format!("thread-{}",msg["id"]),"ephemeral":true},"cwd":"empty",
                    "modelProvider":"openai","model":params["model"],"serviceTier":params["serviceTier"],
                    "sandbox":{"type":"readOnly","networkAccess":false},"approvalPolicy":"never"
                })),
                Some("turn/start") => {
                    let id = &params["threadId"];
                    let speed = params["serviceTier"].as_str().unwrap_or("default");
                    let effort = params["effort"].as_str().unwrap_or("default");
                    let _ = observed
                        .send(json!({"model":params["model"],"speed":speed,"effort":effort}));
                    answer(json!({"turn":{"id":"b"}}));
                    server.inject(json!({"method":"item/agentMessage/delta","params":{"threadId":id,"turnId":"b","itemId":"x","delta":format!("Test response · {speed} speed · {effort} effort")}}));
                    server.inject(json!({"method":"turn/completed","params":{"threadId":id,"turn":{"id":"b","status":"completed"}}}));
                }
                Some("thread/unsubscribe" | "turn/interrupt") => {}
                _ => server.close(),
            }
        }
    });
    let session = Arc::new(Session {
        server,
        cwd: "empty".into(),
        tier: None,
    });
    (session, models, sent)
}
