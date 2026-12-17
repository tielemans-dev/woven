use std::ops::BitOr;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Life {
    Free,
    Held,
    HandedOff,
    Asked,
}

impl Life {
    pub fn waits(self) -> bool {
        matches!(self, Life::HandedOff | Life::Asked)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Event {
    HandOff,
    Take,
    Passkey,
    Ask { holder: bool },
    HandBack,
    MovedOn,
    Keep,
    NotNow,
    Timer,
    Stop { holder: bool },
    Gone { holder: bool },
    Closed,
    Moved,
    Returned,
    GivenBack { stopped: bool },
}

impl Event {
    pub fn way(self) -> &'static str {
        match self {
            Event::Take => "taken over",
            Event::HandBack => "handed back",
            Event::MovedOn => super::tools::MOVED_ON,
            Event::Keep => "kept",
            Event::NotNow => "not now",
            Event::Timer => "not handed back",
            Event::Closed => "closed",
            Event::Moved => "moved",
            Event::Returned | Event::GivenBack { .. } => "",
            Event::Stop { .. } | Event::Gone { .. } => "",
            Event::HandOff | Event::Passkey | Event::Ask { .. } => "",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HeldPage {
    pub document: u64,
    pub password: bool,
    pub one_time_code: bool,
    pub captcha: bool,
}

impl HeldPage {
    pub fn users_step(self) -> bool {
        self.password || self.one_time_code || self.captcha
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Actions(u16);

impl Actions {
    pub const NONE: Self = Self(0);
    pub const TIMER: Self = Self(1);
    pub const HAND_BACK: Self = Self(1 << 2);
    pub const ANSWER: Self = Self(1 << 3);
    pub const DROP: Self = Self(1 << 4);
    pub const NOT_HELD: Self = Self(1 << 5);
    pub const WAITING: Self = Self(1 << 6);
    pub const NOTE: Self = Self(1 << 7);
    pub const CARD: Self = Self(1 << 8);

    pub fn has(self, actions: Actions) -> bool {
        self.0 & actions.0 == actions.0 && actions.0 != 0
    }
}

impl BitOr for Actions {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

pub fn step(life: Life, event: Event) -> (Life, Actions) {
    use Event::*;
    use Life::*;
    type A = Actions;
    let answer = if life.waits() { A::ANSWER } else { A::NONE };
    match (life, event) {
        (Free, HandOff) => (HandedOff, A::TIMER | A::CARD),
        (Free, Passkey) => (Held, A::NONE),
        (Free, Take) => (Held, A::NOTE | A::CARD),
        (_, HandOff | Passkey | Take) => (life, A::NONE),
        (Free, Ask { .. }) | (_, Ask { holder: false }) => (life, A::NOT_HELD),
        (Held, Ask { holder: true }) => (Asked, A::CARD),
        (HandedOff | Asked, Ask { holder: true }) => (life, A::WAITING),
        (Free, HandBack) => (Free, A::HAND_BACK),
        (_, HandBack) => (Free, A::HAND_BACK | answer | A::NOTE | A::CARD),
        (HandedOff, MovedOn) => (Free, A::HAND_BACK | A::ANSWER | A::NOTE | A::CARD),
        (_, MovedOn) => (life, A::NONE),
        (Asked, Keep) => (Held, A::ANSWER | A::NOTE | A::CARD),
        (HandedOff, Timer | NotNow) => (Held, A::ANSWER | A::NOTE | A::CARD),
        (HandedOff | Asked, Stop { holder: true }) => (Held, A::ANSWER | A::CARD),
        (HandedOff | Asked, Gone { holder: true }) => (Held, A::DROP | A::CARD),
        (Free, Closed | Moved | Returned | GivenBack { .. }) => (Free, A::NONE),
        (_, Closed) => (Free, A::HAND_BACK | answer | A::NOTE | A::CARD),
        (_, Moved) => (Free, answer | A::NOTE | A::CARD),
        (_, Returned | GivenBack { .. }) => (Free, answer | A::CARD),
        (_, Keep | Timer | NotNow | Stop { .. } | Gone { .. }) => (life, A::NONE),
    }
}

#[cfg(test)]
mod tests;
