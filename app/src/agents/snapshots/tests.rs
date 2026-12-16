use super::*;

#[test]
fn a_split_code_never_loses_its_label_before_redaction() {
    for fragment in [
        "Your code is\n52 31 16",
        "OTP:\n２４ １０ ６３",
        "Confirmation code: 32\n44\n12",
        "Sign in code:\n47\n33\n06",
        "Password:\nsynthetic-only",
        "Password:\n  \nexample-only",
        "PIN:\n10 26",
        "2026 verification code:\n18 60 11",
        "temporary password =\nexample-only",
    ] {
        let text = format!("Clover\n{fragment}\nMarigold");
        assert!(super::super::check_shared_text(&text).is_err());
        assert_eq!(redact(&text), "Clover\n[line hidden]\nMarigold\n");
    }
    let dinner = "Hotpot in 2026";
    assert!(super::super::check_shared_text(dinner).is_ok());
    assert_eq!(redact(dinner), "Hotpot in 2026\n");
}

#[test]
fn local_paths_and_code_messages_stay_off_the_wire() {
    for line in [
        r"Open C:\Users\fixture\Daily Notes\work.md",
        r"Read \\fixture\private\notes.txt",
        "Reference [notes](/Users/fixture/Library/Local Notes)",
        "Read file:///home/fixture/notes.txt",
        "Verification code １２ ３４ ５６",
        "The passcode is grapevine",
    ] {
        assert!(private_copy(line));
        assert_eq!(redact(line), "[line hidden]\n");
    }
    assert!(private_copy("Reference [link](~/Notes/task.txt)"));
    let text = redact("参考 １２３４５６\nKeep this sentence.");
    assert_eq!(text, "参考 [hidden]\nKeep this sentence.\n");
    assert_eq!(redact(&text), text);
    assert!(!private_copy(&text));
}

fn entry() -> Record {
    Record {
        id: "3".repeat(32),
        card: "4".repeat(32),
        state: State::Pending,
        source: [1; 32],
        digest: [2; 32],
        write: "https://write.test/files/".into(),
        public: "https://read.test/files/".into(),
        size: 19,
        made: 1_800_000_000,
    }
}

fn origin() -> Origin {
    Origin {
        owner: "Default".into(),
        agent: "task-9".into(),
        card: entry().card,
        source: entry().source,
    }
}

#[test]
fn only_plain_reviewable_snapshots_reach_the_host() {
    let endpoint = "https://test.example/share";
    let review = Approval::new(origin(), endpoint, "", "A normal document.\n東京").unwrap();
    assert_eq!(review.write(), "https://test.example/share/");
    assert_eq!(review.public(), review.write());
    for text in [
        "",
        "   ",
        "Upload\u{202e}this",
        "pass\u{200b}word",
        "hello\0",
        "password=private",
        "authorization: bearer TEST",
    ] {
        assert!(Approval::new(origin(), endpoint, "", text).is_err());
    }
    assert!(Approval::new(origin(), endpoint, "http://example.test", "Notes").is_err());
    assert!(Approval::new(origin(), endpoint, "", &"N".repeat(wire::MAX_TEXT + 1)).is_err());
    let credential = "stand-in-token-that-is-not-stored";
    for (write, public, text) in [
        (
            format!("{endpoint}/{credential}/"),
            review.public().to_owned(),
            "safe",
        ),
        (
            review.write().to_owned(),
            format!("{endpoint}/{credential}/"),
            "safe",
        ),
        (
            review.write().to_owned(),
            review.public().to_owned(),
            credential,
        ),
    ] {
        assert_eq!(
            wire::check(&write, &public, &entry().id, credential, Some(text)),
            Err(wire::SECRET)
        );
    }
}

#[test]
fn only_verified_records_can_be_copied_and_failed_deletion_never_loses_the_link() {
    let mut list = Vec::new();
    reserve(&mut list, entry()).unwrap();
    assert!(list[0].link().is_err());
    assert!(reserve(&mut list, entry()).is_err());
    settle(&mut list, &entry(), Err(wire::UNSURE)).unwrap();
    assert!(list[0].state == State::Pending);
    settle(&mut list, &entry(), Err(wire::UNVERIFIED)).unwrap();
    assert!(list[0].link().is_err());
    settle(&mut list, &entry(), Ok(())).unwrap();
    assert_eq!(
        list[0].link().unwrap(),
        format!("https://read.test/files/{}.txt", entry().id)
    );
    assert!(settle(&mut list, &entry(), Ok(())).is_err());
    let mut next = origin();
    assert!(!list[0].outdated(&next));
    next.source = [9; 32];
    assert!(list[0].outdated(&next));
    next.card = "a".repeat(32);
    assert!(!list[0].for_task(&next));
    list[0].state = State::Revoking;
    let removing = list[0].clone();
    settle(&mut list, &removing, Err(wire::STILL_PUBLIC)).unwrap();
    assert!(list[0].link().is_err());
    let data = serde_json::to_string(&list).unwrap();
    let mut reloaded: Vec<Record> = serde_json::from_str(&data).unwrap();
    assert!(valid(&reloaded));
    settle(&mut reloaded, &removing, Ok(())).unwrap();
    assert!(reloaded.is_empty());
    assert!(settle(&mut reloaded, &removing, Ok(())).is_err());
    for error in [wire::NETWORK, wire::DENIED, wire::EXISTS, wire::REFUSED] {
        reserve(&mut reloaded, entry()).unwrap();
        settle(&mut reloaded, &entry(), Err(error)).unwrap();
        assert!(reloaded.is_empty());
    }
}

#[test]
fn rejects_duplicate_addresses_and_caps_link_metadata() {
    let mut row = entry();
    assert!(!valid(&[row.clone(), row.clone()]));
    for bad in [
        "https://example.test/x",
        "javascript:unsafe",
        "http://host.test/",
        "https://host.test/?token=abc",
    ] {
        row.write = bad.to_owned();
        assert!(!valid(&[row.clone()]));
    }
    let mut rows = Vec::new();
    for i in 0..MAX_LINKS {
        let record = Record {
            id: format!("{i:032x}"),
            ..entry()
        };
        reserve(&mut rows, record).unwrap();
    }
    assert!(valid(&rows));
    assert_eq!(reserve(&mut rows, entry()), Err(LIMIT));
}
