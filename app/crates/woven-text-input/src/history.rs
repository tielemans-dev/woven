use super::*;
use std::collections::VecDeque;
use std::time::Instant;

struct Edit {
    text: SharedString,
    selection: Range<usize>,
    reversed: bool,
}

#[derive(Default)]
pub(super) struct History {
    back: VecDeque<Edit>,
    forward: VecDeque<Edit>,
    typing: Option<(usize, Instant)>,
}

fn push(stack: &mut VecDeque<Edit>, edit: Edit) {
    stack.push_back(edit);
    let mut total = 0;
    let keep = stack
        .iter()
        .rev()
        .take(64)
        .take_while(|v| {
            total += v.text.len();
            total <= 512 * 1024
        })
        .count();
    stack.drain(0..stack.len() - keep);
}

impl History {
    pub(super) fn available(&self, redo: bool) -> bool {
        if redo {
            !self.forward.is_empty()
        } else {
            !self.back.is_empty()
        }
    }
}

impl TextInput {
    pub fn with_history(mut self) -> Self {
        if !self.secure {
            self.history = Some(Box::default());
        }
        self
    }

    pub(super) fn clear_history(&mut self) {
        if let Some(history) = self.history.as_deref_mut() {
            *history = History::default();
        }
    }

    fn edit(&self) -> Edit {
        Edit {
            text: self.content.clone(),
            selection: self.selected_range.clone(),
            reversed: self.selection_reversed,
        }
    }

    pub(super) fn checkpoint(&mut self, typing: Option<usize>) {
        if self.history.is_none() || self.secure || self.composing() {
            return;
        }
        let edit = self.edit();
        let h = self.history.as_deref_mut().unwrap();
        let join = typing.is_some()
            && edit.selection.is_empty()
            && h.typing.is_some_and(|(cursor, now)| {
                cursor == edit.selection.start && now.elapsed() < Duration::from_millis(750)
            });
        h.typing = typing.map(|cursor| (cursor, Instant::now()));
        h.forward.clear();
        if !join {
            push(&mut h.back, edit);
        }
    }

    pub(super) fn step_edit(&mut self, redo: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.secure || self.composing() {
            return;
        }
        let now = self.edit();
        let Some(h) = self.history.as_deref_mut() else {
            return;
        };
        let (from, to) = if redo {
            (&mut h.forward, &mut h.back)
        } else {
            (&mut h.back, &mut h.forward)
        };
        let Some(prev) = from.pop_back() else {
            return;
        };
        push(to, now);
        h.typing = None;
        self.content = prev.text;
        self.selected_range = prev.selection;
        self.selection_reversed = prev.reversed;
        self.undirected = false;
        self.pasted = false;
        self.edited = true;
        self.lines = None;
        self.last_layout = None;
        self.word_drag = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_releases_old_text_and_limits_large_entries() {
        let mut stack = VecDeque::new();
        for n in 0..80 {
            push(
                &mut stack,
                Edit {
                    text: n.to_string().into(),
                    selection: 0..0,
                    reversed: false,
                },
            );
        }
        assert_eq!(stack.len(), 64);
        assert_eq!(stack.front().unwrap().text, "16");
        push(
            &mut stack,
            Edit {
                text: "q".repeat(512 * 1024).into(),
                selection: 0..0,
                reversed: false,
            },
        );
        assert_eq!(stack.len(), 1);
    }
}
