use std::sync::Arc;
use super::{Delta, Failure};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Notice {
    Credit,
    Rate,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Report {
    pub tokens: Option<(u32, u32)>,
    pub notice: Option<Notice>,
}

impl Report {
    pub fn failed(&mut self, failure: &Failure) {
        self.notice = match failure {
            Failure::Limit(_) => Some(Notice::Rate),
            Failure::Credit => Some(Notice::Credit),
            _ => None,
        };
    }
}

pub type Receipt = Box<dyn FnOnce(Report) + Send>;
pub type Meter = Arc<dyn Fn() -> Result<Option<Receipt>, &'static str> + Send + Sync>;

#[derive(Default)]
pub(super) struct Attempt {
    receipt: Option<Receipt>,
    report: Report,
}

impl Attempt {
    pub fn start(meter: Option<&Meter>) -> Result<Self, &'static str> {
        Ok(Self {
            receipt: match meter {
                Some(begin) => begin()?,
                None => None,
            },
            ..Self::default()
        })
    }

    pub fn observe(&mut self, delta: &Delta) {
        match delta {
            Delta::Usage { input, output } => self.report.tokens = Some((*input, *output)),
            Delta::Failed(failure) => self.failure(failure),
            Delta::Ended(_) => self.finish(),
            _ => {}
        }
    }

    pub fn failure(&mut self, failure: &Failure) {
        self.report.failed(failure);
        self.finish();
    }

    fn finish(&mut self) {
        if let Some(done) = self.receipt.take() {
            done(self.report);
        }
    }
}

impl Drop for Attempt {
    fn drop(&mut self) {
        self.finish()
    }
}
