use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EditCommand {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    PasteAndMatchStyle,
    Delete,
    SelectAll,
    Uppercase,
    Lowercase,
    Capitalize,
}

impl EditCommand {
    pub fn route(self, perform: bool, window: &mut Window, cx: &mut App) -> bool {
        let field = TYPING.with_borrow(|typing| {
            let (focus, field) = typing.get(&window.window_handle().window_id())?;
            (*focus == window.focused(cx)?)
                .then(|| field.upgrade())
                .flatten()
        });
        let Some(field) = field else {
            return false;
        };
        if !self.enabled(field.read(cx)) {
            return false;
        }
        if perform {
            field.update(cx, |field, cx| self.perform(field, window, cx));
        }
        true
    }

    fn enabled(self, field: &TextInput) -> bool {
        if field.composing() {
            return false;
        }
        let selected = !field.selected_range.is_empty();
        match self {
            Self::Undo | Self::Redo => {
                !field.secure
                    && field
                        .history
                        .as_ref()
                        .is_some_and(|history| history.available(self == Self::Redo))
            }
            Self::Cut | Self::Copy | Self::Uppercase | Self::Lowercase | Self::Capitalize => {
                selected && !field.secure
            }
            Self::Delete => selected,
            Self::SelectAll => !field.content.is_empty(),
            Self::Paste | Self::PasteAndMatchStyle => true,
        }
    }

    pub fn transformed(self, text: &str) -> Option<String> {
        match self {
            Self::Uppercase => Some(text.to_uppercase()),
            Self::Lowercase => Some(text.to_lowercase()),
            Self::Capitalize => Some(capitalize(text)),
            _ => None,
        }
    }

    fn perform(self, field: &mut TextInput, window: &mut Window, cx: &mut Context<TextInput>) {
        match self {
            Self::Undo | Self::Redo => field.step_edit(self == Self::Redo, window, cx),
            Self::Cut => field.cut(&Cut, window, cx),
            Self::Copy => field.copy(&Copy, window, cx),
            Self::Paste | Self::PasteAndMatchStyle => {
                field.paste_as(self == Self::Paste, window, cx)
            }
            Self::Delete => field.delete(&Delete, window, cx),
            Self::SelectAll => field.select_all(&SelectAll, window, cx),
            Self::Uppercase | Self::Lowercase | Self::Capitalize => {
                let range = field.selected_range.clone();
                let text = &field.content[range.clone()];
                if let Some(replacement) = self.transformed(text)
                    && text != replacement
                {
                    field.replace_text_in_range(None, &replacement, window, cx);
                    field.select_whole(range.start..range.start + replacement.len(), window, cx);
                }
            }
        }
    }
}

fn capitalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for part in text.split_word_bounds() {
        let mut letters = part.chars();
        if let Some(first) = letters.next() {
            out.extend(first.to_uppercase());
            out.push_str(&letters.as_str().to_lowercase());
        }
    }
    out
}
