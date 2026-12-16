use super::*;
use futures::StreamExt;

#[test]
fn automated_sessions_cannot_open_the_microphone() {
    assert!(!matches!(Source::choose(), Ok(Source::Local(_))));
    assert!(begin().is_err());
}

#[cfg(not(feature = "prod"))]
#[test]
fn stop_waits_for_review_and_dropping_a_capture_discards_the_sample() {
    async_io::block_on(async {
        for action in ["stop", "close", "lock"] {
            let (events, mut incoming) = mpsc::unbounded();
            let (finish, done) = oneshot::channel();
            let (cancelled_by_user, cancelled) = oneshot::channel();
            let session = Session(Rc::new(Control {
                finish: Cell::new(Some(finish)),
                cancel: Cell::new(Some(cancelled_by_user)),
            }));
            ACTIVE.with_borrow_mut(|current| *current = Rc::downgrade(&session.0));
            let stream = listen(
                Source::Sample("Two apple trees".into()),
                done,
                cancelled,
                events,
            );
            let check = async {
                assert!(matches!(incoming.next().await, Some(Event::Listening)));
                assert!(matches!(
                    begin(),
                    Err("Finish dictation in the other window first.")
                ));
                match action {
                    "close" => drop(session),
                    "lock" => cancel(),
                    _ => {
                        session.finish();
                        session.finish();
                        assert!(
                            matches!(incoming.next().await, Some(Event::Review(s)) if s == "Two apple trees")
                        );
                        return;
                    }
                }
                assert!(matches!(incoming.next().await, Some(Event::Cancelled)));
                assert!(incoming.next().await.is_none());
            };
            futures::join!(stream, check);
            assert!(ACTIVE.with_borrow(Weak::upgrade).is_none());
        }
    });
}
