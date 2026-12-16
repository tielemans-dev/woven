use super::stamp;
use gpui::{App, Global};
use std::collections::VecDeque;
use std::time::SystemTime;

const MAX: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RuntimeEvent {
    Started,
    ServiceReady,
    ServiceUnavailable,
    ServiceStopped,
}

impl RuntimeEvent {
    fn label(self) -> &'static str {
        match self {
            Self::Started => "Browser started",
            Self::ServiceReady => "Local agent service started",
            Self::ServiceUnavailable => "Local agent service couldn’t start",
            Self::ServiceStopped => "Local agent service stopped",
        }
    }

    pub fn record(self, cx: &mut App) {
        let session = cx.default_global::<Session>();
        session.push(SystemTime::now(), self);
    }
}

#[derive(Default)]
pub(super) struct Session(VecDeque<(SystemTime, RuntimeEvent)>);

impl Global for Session {}

impl Session {
    fn push(&mut self, when: SystemTime, event: RuntimeEvent) {
        if self.0.len() >= MAX {
            self.0.pop_front();
        }
        self.0.push_back((when, event));
    }

    pub(super) fn lines(cx: &App) -> Vec<(String, &'static str)> {
        let Some(session) = cx.try_global::<Self>() else {
            return Vec::new();
        };
        session
            .0
            .iter()
            .map(|(when, event)| (stamp(*when, "%H:%M:%S"), event.label()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_only_the_latest_fixed_event_names() {
        let mut session = Session::default();
        for _ in 0..MAX * 2 {
            session.push(SystemTime::UNIX_EPOCH, RuntimeEvent::Started);
        }
        assert_eq!(session.0.len(), MAX);
        session.push(SystemTime::UNIX_EPOCH, RuntimeEvent::ServiceUnavailable);
        assert_eq!(session.0.len(), MAX);
        assert_eq!(
            session.0.back().unwrap().1.label(),
            "Local agent service couldn’t start"
        );
    }
}
