use super::super::{Connect, prepare};
use super::*;
use zeroize::Zeroizing;

fn source(c: &mut Connections, name: &str, protocol: &str, base: &str, model: &str) -> String {
    let form = Connect {
        name: name.into(),
        protocol: protocol.into(),
        base: base.into(),
        model: model.into(),
        key: Zeroizing::new(if protocol == "compat" {
            String::new()
        } else {
            "FAKE_TEST_KEY".into()
        }),
        keep_key: false,
    };
    let s = prepare(&form, c).unwrap();
    let id = s.id.clone();
    c.sources.push(s);
    id
}
fn pass() -> Secret {
    Secret::new(b"synthetic model phrase".to_vec())
}
fn tmp() -> PathBuf {
    let mut raw = [0u8; 8];
    getrandom::fill(&mut raw).unwrap();
    std::env::temp_dir().join(format!(
        "portable-{:016x}.{EXTENSION}",
        u64::from_be_bytes(raw)
    ))
}
fn all(_: &str) -> bool {
    true
}
fn chat_ok(c: &Connections) -> impl Fn(&Target) -> bool + '_ {
    move |(id, m)| {
        c.sources
            .iter()
            .any(|s| s.id == *id && s.models.iter().any(|x| x.id == *m))
    }
}

#[test]
fn portable_export_carries_only_role_identity_and_model() {
    let mut c = Connections::default();
    let openai = source(
        &mut c,
        "Work OpenAI",
        "openai",
        "https://api.openai.com",
        "gpt-4o",
    );
    let local = source(
        &mut c,
        "Ollama",
        "compat",
        "http://localhost:11434/v1",
        "llama-test:8b",
    );
    let custom = source(
        &mut c,
        "Private",
        "compat",
        "https://gateway.example.test/team/v1",
        "secret-model",
    );
    c.preferred = Some((openai.clone(), "gpt-4o".into()));
    c.light = Some((local.clone(), "llama-test:8b".into()));
    c.image = Some((custom.clone(), "secret-model".into()));
    let out = c.outgoing().unwrap();
    assert_eq!(out.bundle.choices.len(), 2);
    assert_eq!(out.skipped.len(), 1);
    let text = serde_json::to_string(&out.bundle).unwrap();
    for word in [
        "Work",
        "11434",
        "127.0.0.1",
        "localhost",
        "api.openai.com",
        "gateway",
        "team",
        "secret",
        "source-",
        "FAKE_TEST_KEY",
        &openai,
        &local,
        &custom,
    ] {
        assert!(!text.contains(word), "{word} leaked");
    }
    assert!(text.contains("\"openai\"") && text.contains("\"local\""));
    assert_eq!(Connections::default().outgoing(), Err(NOTHING));
}

#[test]
fn portable_identity_is_conservative() {
    let mut c = Connections::default();
    for (name, base) in [
        ("A", "http://127.0.0.1:1234/v1"),
        ("B", "http://[::1]:8080"),
        ("C", "http://127.0.0.1:9000/custom/v1"),
        ("D", "https://openrouter.ai/api/v1"),
        ("E", "https://other.example/api/v1"),
    ] {
        source(&mut c, name, "compat", base, "m");
    }
    let ids = c.sources.iter().map(identity).collect::<Vec<_>>();
    assert_eq!(
        ids,
        [Some(LOCAL), Some(LOCAL), None, Some("openrouter"), None]
    );
    for bad in [
        "",
        "/etc/passwd",
        "http://x/y",
        "a b",
        "../up",
        "C:/Users/Example",
        "sk-0123EXAMPLE9876EXAMPLE",
        ".env",
        "x@y",
        "k\u{202e}",
    ] {
        assert!(!valid_model(bad), "{bad}");
    }
    assert!(valid_model("anthropic/claude-test-1.5") && valid_model("llama3.1:8b"));
}

#[test]
fn portable_binding_refuses_ambiguity_and_reports_setup() {
    let mut sender = Connections::default();
    let a = source(
        &mut sender,
        "OpenAI",
        "openai",
        "https://api.openai.com",
        "gpt-4o",
    );
    let l = source(
        &mut sender,
        "Ollama",
        "compat",
        "http://127.0.0.1:11434/v1",
        "shared",
    );
    let g = source(
        &mut sender,
        "Groq",
        "compat",
        "https://api.groq.com/openai/v1",
        "fast",
    );
    sender.preferred = Some((a, "gpt-4o".into()));
    sender.light = Some((l, "shared".into()));
    sender.image = Some((g, "draw".into()));
    let bundle = sender.outgoing().unwrap().bundle;

    let empty = Connections::default();
    let rows = bind(&empty, &bundle, &all, &|_| true);
    assert!(rows.iter().all(|r| r.outcome == Outcome::Connect));

    let mut here = Connections::default();
    let mine = source(
        &mut here,
        "My OpenAI",
        "openai",
        "https://api.openai.com",
        "gpt-4.1",
    );
    source(
        &mut here,
        "Ollama",
        "compat",
        "http://127.0.0.1:11434/v1",
        "shared",
    );
    source(
        &mut here,
        "LM Studio",
        "compat",
        "http://127.0.0.1:1234/v1",
        "shared",
    );
    let groq = source(
        &mut here,
        "Groq",
        "compat",
        "https://api.groq.com/openai/v1",
        "fast",
    );
    let rows = bind(&here, &bundle, &all, &chat_ok(&here));
    assert_eq!(rows[0].outcome, Outcome::Missing("My OpenAI".into()));
    assert_eq!(rows[1].outcome, Outcome::Ambiguous);
    assert_eq!(rows[2].outcome, Outcome::Missing("Groq".into()));
    let service = here.sources.iter_mut().find(|s| s.id == groq).unwrap();
    service.models =
        super::super::restore_models(service.wire, &[serde_json::json!({"id":"draw"})]);
    let rows = bind(&here, &bundle, &all, &chat_ok(&here));
    assert!(
        matches!(&rows[2].outcome,Outcome::Change{target,from:None,..} if *target==(groq.clone(),"draw".into()))
    );

    let rows = bind(&here, &bundle, &|id| id != groq, &chat_ok(&here));
    assert_eq!(rows[2].outcome, Outcome::Reconnect("Groq".into()));

    here.sources
        .iter_mut()
        .find(|s| s.id == mine)
        .unwrap()
        .models = restore_models_for_test("gpt-4o");
    here.preferred = Some((mine.clone(), "gpt-4o".into()));
    let rows = bind(&here, &bundle, &all, &chat_ok(&here));
    assert_eq!(rows[0].outcome, Outcome::Same);
}
fn restore_models_for_test(id: &str) -> Vec<crate::agents::model::Listed> {
    super::super::restore_models(
        super::super::protocol("openai").unwrap(),
        &[serde_json::json!({"id":id})],
    )
}

#[test]
fn portable_file_is_encrypted_bound_new_and_strict() {
    let mut c = Connections::default();
    let a = source(
        &mut c,
        "OpenAI",
        "openai",
        "https://api.openai.com",
        "gpt-4o",
    );
    c.preferred = Some((a, "gpt-4o".into()));
    let out = c.outgoing().unwrap();
    let path = tmp();
    encrypt(path.clone(), out.clone(), pass())
        .unwrap()
        .write()
        .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    let raw = std::fs::read(&path).unwrap();
    assert!(!raw.windows(6).any(|w| w == b"gpt-4o") && !raw.windows(6).any(|w| w == b"openai"));
    assert!(
        encrypt(path.clone(), out.clone(), pass()).is_err(),
        "never replaces"
    );
    assert_eq!(open(path.clone(), pass()).unwrap(), out.bundle);
    assert_eq!(
        open(path.clone(), Secret::new(b"wrong phrase here".to_vec())),
        Err(OPEN)
    );
    assert!(
        encrypt(
            std::path::PathBuf::from("relative.wovenmodels"),
            out.clone(),
            pass()
        )
        .is_err()
    );
    assert!(encrypt(path.with_extension("txt"), out.clone(), pass()).is_err());
    assert!(encrypt(tmp(), out.clone(), Secret::new(b"short".to_vec())).is_err());

    let other = tmp();
    let (store, _) = Store::open::<Bundle>(
        other.clone(),
        crate::product::format_id::LIBRARY.into(),
        pass(),
        true,
        None,
    )
    .unwrap();
    std::fs::write(&other, store.seal(&out.bundle).unwrap()).unwrap();
    assert_eq!(
        open(other.clone(), pass()),
        Err(OPEN),
        "other formats don't open"
    );

    let big = tmp();
    std::fs::write(&big, vec![0u8; MAX_FILE as usize + 1]).unwrap();
    assert_eq!(open(big.clone(), pass()), Err(BAD));
    for p in [path, other, big] {
        std::fs::remove_file(p).unwrap();
    }
}

#[test]
fn portable_parsing_rejects_forged_content() {
    let ok = |choices: Vec<Choice>| {
        check(&Bundle {
            format: FORMAT,
            choices,
        })
    };
    let c = |role, provider: &str, model: &str| Choice {
        role,
        provider: provider.into(),
        model: model.into(),
    };
    assert!(ok(vec![c(Role::Chat, "openai", "gpt-4o")]).is_ok());
    assert!(ok(vec![]).is_err());
    assert!(
        ok(vec![
            c(Role::Chat, "openai", "a"),
            c(Role::Chat, "local", "b")
        ])
        .is_err()
    );
    assert!(ok(vec![c(Role::Chat, "https://evil.test", "a")]).is_err());
    assert!(ok(vec![c(Role::Image, "anthropic", "a")]).is_err());
    assert!(ok(vec![c(Role::Chat, "local", "http://127.0.0.1/x")]).is_err());
    assert!(
        check(&Bundle {
            format: 2,
            choices: vec![c(Role::Chat, "openai", "a")]
        })
        .is_err()
    );
    assert!(serde_json::from_str::<Bundle>(r#"{"format":1,"choices":[],"key":"x"}"#).is_err());
    assert!(
        serde_json::from_str::<Bundle>(
            r#"{"format":1,"choices":[{"role":"chat","provider":"openai","model":"a","base":"x"}]}"#
        )
        .is_err()
    );
}
