use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use crate::text::words;

const UNDO_LIMIT: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Edit {
    Insert,
    Delete,
    Compose,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct State {
    text: String,
    selection: Range<usize>,
    reversed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextBuffer {
    text: String,
    selection: Range<usize>,
    reversed: bool,
    marked: Option<Range<usize>>,
    max_len: Option<usize>,
    undo: Vec<State>,
    redo: Vec<State>,
    group: Option<(Edit, usize)>,
}

impl TextBuffer {
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        let end = text.len();
        Self {
            text,
            selection: end..end,
            ..Self::default()
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn len(&self) -> usize {
        self.text.len()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn grapheme_count(&self) -> usize {
        self.text.graphemes(true).count()
    }

    pub fn selection(&self) -> Range<usize> {
        self.selection.clone()
    }

    pub fn selected_text(&self) -> &str {
        &self.text[self.selection.clone()]
    }

    pub fn reversed(&self) -> bool {
        self.reversed
    }

    pub fn cursor(&self) -> usize {
        if self.reversed {
            self.selection.start
        } else {
            self.selection.end
        }
    }

    pub fn anchor(&self) -> usize {
        if self.reversed {
            self.selection.end
        } else {
            self.selection.start
        }
    }

    pub fn marked(&self) -> Option<Range<usize>> {
        self.marked.clone()
    }

    pub fn is_composing(&self) -> bool {
        self.marked.is_some()
    }

    pub fn max_len(&self) -> Option<usize> {
        self.max_len
    }

    pub fn set_max_len(&mut self, max_len: Option<usize>) {
        self.max_len = max_len;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn set_text(&mut self, text: &str) {
        let text = self.fit(0..self.text.len(), text).unwrap_or("").to_string();
        let end = text.len();
        self.text = text;
        self.selection = end..end;
        self.reversed = false;
        self.marked = None;
        self.undo.clear();
        self.redo.clear();
        self.group = None;
    }

    pub fn clamp(&self, offset: usize) -> usize {
        let mut offset = offset.min(self.text.len());
        while !self.text.is_char_boundary(offset) {
            offset -= 1;
        }
        offset
    }

    fn clamp_range(&self, range: Range<usize>) -> Range<usize> {
        let (start, end) = (self.clamp(range.start), self.clamp(range.end));
        start.min(end)..start.max(end)
    }

    pub fn select(&mut self, range: Range<usize>, reversed: bool) {
        self.selection = self.clamp_range(range);
        self.reversed = reversed && !self.selection.is_empty();
        self.group = None;
    }

    pub fn select_to(&mut self, offset: usize) {
        let (anchor, cursor) = (self.anchor(), self.clamp(offset));
        self.selection = anchor.min(cursor)..anchor.max(cursor);
        self.reversed = cursor < anchor;
        self.group = None;
    }

    pub fn move_to(&mut self, offset: usize) {
        let offset = self.clamp(offset);
        self.selection = offset..offset;
        self.reversed = false;
        self.group = None;
    }

    pub fn select_all(&mut self) {
        self.select(0..self.text.len(), false);
    }

    fn fit<'a>(&self, range: Range<usize>, text: &'a str) -> Option<&'a str> {
        let Some(max) = self.max_len else {
            return Some(text);
        };
        let (head, tail) = (&self.text[..range.start], &self.text[range.end..]);
        let count = |cut: usize| {
            let mut joined = String::with_capacity(head.len() + cut + tail.len());
            joined.push_str(head);
            joined.push_str(&text[..cut]);
            joined.push_str(tail);
            joined.graphemes(true).count()
        };
        let mut cuts: Vec<usize> = text.grapheme_indices(true).map(|(at, _)| at).collect();
        cuts.push(text.len());
        cuts.into_iter()
            .rev()
            .find(|&cut| count(cut) <= max)
            .map(|cut| &text[..cut])
    }

    fn state(&self) -> State {
        State {
            text: self.text.clone(),
            selection: self.selection.clone(),
            reversed: self.reversed,
        }
    }

    fn restore(&mut self, state: State) {
        self.text = state.text;
        self.selection = state.selection;
        self.reversed = state.reversed;
        self.marked = None;
        self.group = None;
    }

    fn record(&mut self, edit: Edit, range: &Range<usize>) {
        let joins = match (self.group, edit) {
            (Some((Edit::Insert, at)), Edit::Insert) => range.is_empty() && range.start == at,
            (Some((Edit::Delete, at)), Edit::Delete) => range.end == at || range.start == at,
            (Some((Edit::Compose, at)), Edit::Compose) => range.start == at,
            _ => false,
        };
        if !joins {
            self.undo.push(self.state());
            if self.undo.len() > UNDO_LIMIT {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
    }

    fn target(&self, range: Option<Range<usize>>) -> Range<usize> {
        match range {
            Some(range) => self.clamp_range(range),
            None => self.marked.clone().unwrap_or(self.selection.clone()),
        }
    }

    fn splice(&mut self, range: Range<usize>, text: &str) {
        self.text.replace_range(range, text);
    }

    pub fn replace(&mut self, range: Option<Range<usize>>, text: &str) -> bool {
        let range = self.target(range);
        let Some(text) = self.fit(range.clone(), text) else {
            return false;
        };
        let composing = self.marked.is_some();
        if range.is_empty() && text.is_empty() {
            self.marked = None;
            if composing {
                self.group = None;
            }
            return composing;
        }
        let edit = match (composing, text.is_empty()) {
            (true, _) => Edit::Compose,
            (false, true) => Edit::Delete,
            (false, false) => Edit::Insert,
        };
        self.record(edit, &range);
        self.splice(range.clone(), text);
        let end = range.start + text.len();
        self.selection = end..end;
        self.reversed = false;
        self.marked = None;
        self.group = match edit {
            Edit::Insert => Some((Edit::Insert, end)),
            Edit::Delete => Some((Edit::Delete, range.start)),
            Edit::Compose => None,
        };
        true
    }

    pub fn replace_and_mark(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
    ) -> bool {
        let range = self.target(range);
        let Some(text) = self.fit(range.clone(), text) else {
            return false;
        };
        if range.is_empty() && text.is_empty() {
            let was = self.marked.take().is_some();
            return was;
        }
        self.record(Edit::Compose, &range);
        self.splice(range.clone(), text);
        let start = range.start;
        self.marked = (!text.is_empty()).then(|| start..start + text.len());
        let local = |offset: usize| {
            let mut offset = offset.min(text.len());
            while !text.is_char_boundary(offset) {
                offset -= 1;
            }
            start + offset
        };
        self.selection = match selected {
            Some(selected) => {
                let (a, b) = (local(selected.start), local(selected.end));
                a.min(b)..a.max(b)
            }
            None => start + text.len()..start + text.len(),
        };
        self.reversed = false;
        self.group = Some((Edit::Compose, start));
        true
    }

    pub fn unmark(&mut self) -> bool {
        let was = self.marked.take().is_some();
        if was {
            self.group = None;
        }
        was
    }

    pub fn previous_grapheme(&self, offset: usize) -> usize {
        let offset = self.clamp(offset);
        self.text[..offset]
            .grapheme_indices(true)
            .next_back()
            .map_or(0, |(at, _)| at)
    }

    pub fn next_grapheme(&self, offset: usize) -> usize {
        let offset = self.clamp(offset);
        self.text[offset..]
            .graphemes(true)
            .next()
            .map_or(offset, |grapheme| offset + grapheme.len())
    }

    pub fn previous_word_start(&self, offset: usize) -> usize {
        words::previous_word_start(&self.text, self.clamp(offset))
    }

    pub fn next_word_end(&self, offset: usize) -> usize {
        words::next_word_end(&self.text, self.clamp(offset))
    }

    pub fn word_at(&self, offset: usize) -> Range<usize> {
        words::word_at(&self.text, self.clamp(offset))
    }

    pub fn line_start(&self, offset: usize) -> usize {
        let offset = self.clamp(offset);
        self.text[..offset].rfind('\n').map_or(0, |at| at + 1)
    }

    pub fn line_end(&self, offset: usize) -> usize {
        let offset = self.clamp(offset);
        self.text[offset..]
            .find('\n')
            .map_or(self.text.len(), |at| offset + at)
    }

    pub fn line_at(&self, offset: usize) -> Range<usize> {
        self.line_start(offset)..self.line_end(offset)
    }

    pub fn delete_to(&mut self, offset: usize) -> bool {
        if !self.selection.is_empty() {
            return self.replace(None, "");
        }
        let (cursor, offset) = (self.cursor(), self.clamp(offset));
        if cursor == offset {
            return false;
        }
        self.marked = None;
        self.replace(Some(cursor.min(offset)..cursor.max(offset)), "")
    }

    pub fn delete_backward(&mut self) -> bool {
        self.delete_to(self.previous_grapheme(self.cursor()))
    }

    pub fn delete_forward(&mut self) -> bool {
        self.delete_to(self.next_grapheme(self.cursor()))
    }

    pub fn undo(&mut self) -> bool {
        let Some(state) = self.undo.pop() else {
            return false;
        };
        self.redo.push(self.state());
        self.restore(state);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(state) = self.redo.pop() else {
            return false;
        };
        self.undo.push(self.state());
        self.restore(state);
        true
    }

    pub fn offset_to_utf16(&self, offset: usize) -> usize {
        self.text[..self.clamp(offset)].encode_utf16().count()
    }

    pub fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf16 = 0;
        for (at, char) in self.text.char_indices() {
            utf16 += char.len_utf16();
            if utf16 > offset {
                return at;
            }
        }
        self.text.len()
    }

    pub fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    pub fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        let (start, end) = (
            self.offset_from_utf16(range.start),
            self.offset_from_utf16(range.end),
        );
        start.min(end)..start.max(end)
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn at(text: &str, cursor: usize) -> TextBuffer {
        let mut buffer = TextBuffer::new(text);
        buffer.move_to(cursor);
        buffer
    }

    #[test]
    fn a_new_buffer_puts_the_caret_at_the_end() {
        let buffer = TextBuffer::new("hello");
        assert_eq!(buffer.selection(), 5..5);
        assert_eq!(buffer.cursor(), 5);
        assert!(!buffer.is_composing());
    }

    #[test]
    fn typing_inserts_at_the_caret_and_replaces_a_selection() {
        let mut buffer = at("held", 3);
        buffer.replace(None, "lo wor");
        assert_eq!(buffer.text(), "hello word");
        assert_eq!(buffer.cursor(), 9);
        buffer.select(6..10, false);
        buffer.replace(None, "there");
        assert_eq!(buffer.text(), "hello there");
        assert_eq!(buffer.selection(), 11..11);
    }

    #[test]
    fn backspace_deletes_whole_graphemes() {
        let mut buffer = TextBuffer::new("e\u{301}👍🏽🇳🇱");
        assert!(buffer.delete_backward());
        assert_eq!(buffer.text(), "e\u{301}👍🏽");
        assert!(buffer.delete_backward());
        assert_eq!(buffer.text(), "e\u{301}");
        assert!(buffer.delete_backward());
        assert_eq!(buffer.text(), "");
        assert!(!buffer.delete_backward());
    }

    #[test]
    fn forward_delete_removes_the_next_grapheme_and_stops_at_the_end() {
        let mut buffer = at("a👨‍👩‍👧b", 1);
        assert!(buffer.delete_forward());
        assert_eq!(buffer.text(), "ab");
        buffer.move_to(2);
        assert!(!buffer.delete_forward());
    }

    #[test]
    fn select_to_extends_from_the_anchor_in_either_direction() {
        let mut buffer = at("hello world", 5);
        buffer.select_to(0);
        assert_eq!((buffer.selection(), buffer.reversed()), (0..5, true));
        buffer.select_to(11);
        assert_eq!((buffer.selection(), buffer.reversed()), (5..11, false));
        assert_eq!(buffer.selected_text(), " world");
    }

    #[test]
    fn selection_offsets_are_clamped_onto_character_boundaries() {
        let mut buffer = TextBuffer::new("한글");
        buffer.select(1..100, false);
        assert_eq!(buffer.selection(), 0..6);
        buffer.move_to(4);
        assert_eq!(buffer.cursor(), 3);
    }

    #[test]
    fn word_motion_and_deletion_follow_word_boundaries() {
        let mut buffer = TextBuffer::new("hello big world");
        assert_eq!(buffer.previous_word_start(15), 10);
        assert_eq!(buffer.next_word_end(0), 5);
        buffer.delete_to(buffer.previous_word_start(buffer.cursor()));
        assert_eq!(buffer.text(), "hello big ");
        buffer.move_to(0);
        buffer.delete_to(buffer.next_word_end(0));
        assert_eq!(buffer.text(), " big ");
        assert_eq!(buffer.word_at(2), 1..4);
    }

    #[test]
    fn line_motion_finds_the_logical_line_around_the_caret() {
        let buffer = TextBuffer::new("one\ntwo three\nfour");
        assert_eq!(buffer.line_start(6), 4);
        assert_eq!(buffer.line_end(6), 13);
        assert_eq!(buffer.line_at(15), 14..18);
        assert_eq!(buffer.line_at(2), 0..3);
        let single = TextBuffer::new("single line");
        assert_eq!(single.line_at(4), 0..11);
    }

    #[test]
    fn max_len_counts_graphemes_and_truncates_insertions() {
        let mut buffer = TextBuffer::new("");
        buffer.set_max_len(Some(3));
        buffer.replace(None, "e\u{301}👍🏽xyz");
        assert_eq!(buffer.text(), "e\u{301}👍🏽x");
        assert!(!buffer.replace(None, "q"));
        buffer.select(0..buffer.len(), false);
        buffer.replace(None, "abcd");
        assert_eq!(buffer.text(), "abc");
        buffer.set_text("toolong");
        assert_eq!(buffer.text(), "too");
    }

    #[test]
    fn utf16_offsets_count_surrogate_pairs() {
        let buffer = TextBuffer::new("a😀b");
        assert_eq!(buffer.offset_to_utf16(5), 3);
        assert_eq!(buffer.offset_from_utf16(3), 5);
        assert_eq!(buffer.offset_from_utf16(2), 1);
        assert_eq!(buffer.offset_from_utf16(99), 6);
        assert_eq!(buffer.range_from_utf16(&Range { start: 4, end: 1 }), 1..6);
    }

    #[test]
    fn marking_replaces_the_marked_range_until_it_is_committed() {
        let mut buffer = TextBuffer::new("x");
        buffer.replace_and_mark(None, "ㅎ", None);
        buffer.replace_and_mark(None, "하", None);
        buffer.replace_and_mark(None, "한", None);
        assert_eq!(buffer.text(), "x한");
        assert_eq!(buffer.marked(), Some(1..4));
        buffer.replace(None, "한");
        assert_eq!(buffer.text(), "x한");
        assert_eq!(buffer.marked(), None);
        assert_eq!(buffer.cursor(), 4);
    }

    #[test]
    fn marked_selection_is_relative_to_the_marked_text() {
        let mut buffer = TextBuffer::new("ab");
        buffer.move_to(1);
        buffer.replace_and_mark(None, "にほん", Some(3..6));
        assert_eq!(buffer.marked(), Some(1..10));
        assert_eq!(buffer.selection(), 4..7);
        buffer.replace_and_mark(None, "", None);
        assert_eq!(buffer.text(), "ab");
        assert_eq!(buffer.marked(), None);
    }

    #[test]
    fn consecutive_typing_undoes_in_one_step_and_redo_restores_it() {
        let mut buffer = TextBuffer::new("");
        for char in ["h", "e", "y"] {
            buffer.replace(None, char);
        }
        buffer.move_to(0);
        buffer.replace(None, ">");
        assert_eq!(buffer.text(), ">hey");
        assert!(buffer.undo());
        assert_eq!((buffer.text(), buffer.selection()), ("hey", 0..0));
        assert!(buffer.undo());
        assert_eq!((buffer.text(), buffer.selection()), ("", 0..0));
        assert!(!buffer.undo());
        assert!(buffer.redo());
        assert!(buffer.redo());
        assert_eq!((buffer.text(), buffer.selection()), (">hey", 1..1));
        assert!(!buffer.redo());
    }

    #[test]
    fn consecutive_backspaces_undo_in_one_step() {
        let mut buffer = TextBuffer::new("hello");
        buffer.delete_backward();
        buffer.delete_backward();
        assert_eq!(buffer.text(), "hel");
        buffer.undo();
        assert_eq!(buffer.text(), "hello");
    }

    #[test]
    fn a_whole_composition_undoes_in_one_step() {
        let mut buffer = TextBuffer::new("");
        for mark in ["ㅎ", "하", "한"] {
            buffer.replace_and_mark(None, mark, None);
        }
        buffer.replace(None, "한");
        buffer.undo();
        assert_eq!(buffer.text(), "");
        assert!(!buffer.can_undo());
    }

    fn limited(max: usize) -> TextBuffer {
        let mut buffer = TextBuffer::new("");
        buffer.set_max_len(Some(max));
        buffer
    }

    #[test]
    fn marking_over_half_a_joined_grapheme_never_exceeds_the_limit() {
        let mut buffer = limited(1);
        buffer.replace(None, "😀\u{200d}😀");
        buffer.replace_and_mark(None, "éaa한", None);
        let range = buffer.range_from_utf16(&(2..0));
        assert_eq!(range, 0..4);
        buffer.replace_and_mark(Some(range), "x", Some(0..1));
        assert!(buffer.grapheme_count() <= 1);
        assert_eq!(buffer.text(), "😀\u{200d}😀");
    }

    #[test]
    fn replacing_half_a_joined_grapheme_keeps_the_limit_and_the_text() {
        let mut buffer = limited(1);
        buffer.replace(None, "😀\u{200d}😀");
        assert!(!buffer.replace(Some(0..4), ""));
        assert!(!buffer.replace(Some(4..7), ""));
        assert_eq!(buffer.text(), "😀\u{200d}😀");
        assert!(buffer.replace(Some(0..11), "ab"));
        assert_eq!(buffer.text(), "a");
        assert!(buffer.grapheme_count() <= 1);
    }

    #[test]
    fn a_limit_counts_graphemes_that_form_across_the_edit() {
        let mut buffer = limited(2);
        buffer.replace(None, "e");
        buffer.replace(None, "\u{301}");
        buffer.replace(None, "a");
        assert_eq!(buffer.text(), "e\u{301}a");
        buffer.replace_and_mark(Some(1..3), "\u{301}\u{301}", None);
        assert!(buffer.grapheme_count() <= 2);
        buffer.replace_and_mark(Some(0..0), "zz", None);
        assert!(buffer.grapheme_count() <= 2);
        let marked = buffer.marked();
        assert!(marked.is_none_or(|m| buffer.text().is_char_boundary(m.end)));
    }

    #[test]
    fn set_text_clears_history_and_composition() {
        let mut buffer = TextBuffer::new("");
        buffer.replace(None, "a");
        buffer.replace_and_mark(None, "ㅎ", None);
        buffer.set_text("fresh");
        assert_eq!(buffer.text(), "fresh");
        assert!(!buffer.is_composing() && !buffer.can_undo() && !buffer.can_redo());
    }

    #[derive(Clone, Debug)]
    enum Op {
        Type(String),
        Mark(String),
        Commit(String),
        Select(usize, usize),
        Move(usize),
        Back,
        Forward,
        WordBack,
        Utf16(usize, usize),
    }

    fn text() -> impl Strategy<Value = String> {
        "[a-z é\u{301}😀👍🏽🇳🇱한ㅎ\u{200d}\n]{0,6}"
    }

    fn op() -> impl Strategy<Value = Op> {
        prop_oneof![
            text().prop_map(Op::Type),
            text().prop_map(Op::Mark),
            text().prop_map(Op::Commit),
            (0usize..40, 0usize..40).prop_map(|(a, b)| Op::Select(a, b)),
            (0usize..40).prop_map(Op::Move),
            Just(Op::Back),
            Just(Op::Forward),
            Just(Op::WordBack),
            (0usize..40, 0usize..40).prop_map(|(a, b)| Op::Utf16(a, b)),
        ]
    }

    fn run(buffer: &mut TextBuffer, op: &Op) {
        match op {
            Op::Type(text) => {
                buffer.unmark();
                buffer.replace(None, text);
            }
            Op::Mark(text) => {
                buffer.replace_and_mark(None, text, None);
            }
            Op::Commit(text) => {
                buffer.replace(None, text);
            }
            Op::Select(a, b) => buffer.select(*a..*b, a > b),
            Op::Move(offset) => buffer.move_to(*offset),
            Op::Back => {
                buffer.unmark();
                buffer.delete_backward();
            }
            Op::Forward => {
                buffer.unmark();
                buffer.delete_forward();
            }
            Op::WordBack => {
                buffer.unmark();
                buffer.delete_to(buffer.previous_word_start(buffer.cursor()));
            }
            Op::Utf16(a, b) => {
                let range = buffer.range_from_utf16(&(*a..*b));
                buffer.replace_and_mark(Some(range), "x", Some(0..1));
            }
        }
    }

    fn sound(buffer: &TextBuffer) -> Result<(), TestCaseError> {
        let text = buffer.text();
        let selection = buffer.selection();
        prop_assert!(selection.start <= selection.end && selection.end <= text.len());
        prop_assert!(text.is_char_boundary(selection.start));
        prop_assert!(text.is_char_boundary(selection.end));
        if let Some(marked) = buffer.marked() {
            prop_assert!(marked.start < marked.end && marked.end <= text.len());
            prop_assert!(text.is_char_boundary(marked.start));
            prop_assert!(text.is_char_boundary(marked.end));
        }
        Ok(())
    }

    proptest! {
        #[test]
        fn utf16_offsets_round_trip_on_every_character_boundary(text in "\\PC{0,24}") {
            let buffer = TextBuffer::new(text.clone());
            for offset in 0..=text.len() {
                let utf16 = buffer.offset_to_utf16(offset);
                let back = buffer.offset_from_utf16(utf16);
                prop_assert!(text.is_char_boundary(back));
                if text.is_char_boundary(offset) {
                    prop_assert_eq!(back, offset);
                }
            }
            let total = text.encode_utf16().count();
            for utf16 in 0..=total + 2 {
                let offset = buffer.offset_from_utf16(utf16);
                prop_assert!(text.is_char_boundary(offset));
                prop_assert!(buffer.offset_to_utf16(offset) <= utf16.min(total));
            }
        }

        #[test]
        fn grapheme_deletes_never_split_a_grapheme_or_panic(
            text in "[a-z\u{301}\u{300}\u{200d}😀👍🏽🇳🇱👨‍👩‍👧한e]{0,16}",
            pick in 0usize..80,
            forward in any::<bool>(),
        ) {
            let mut bounds: Vec<usize> = text.grapheme_indices(true).map(|(at, _)| at).collect();
            bounds.push(text.len());
            let mut buffer = at(&text, bounds[pick % bounds.len()]);
            let deleted = if forward { buffer.delete_forward() } else { buffer.delete_backward() };
            sound(&buffer)?;
            if deleted {
                let after = buffer.text();
                let whole = bounds
                    .windows(2)
                    .any(|pair| format!("{}{}", &text[..pair[0]], &text[pair[1]..]) == after);
                prop_assert!(whole, "{:?} became {:?}", text, after);
            } else {
                prop_assert_eq!(buffer.text(), text.as_str());
            }
        }

        #[test]
        fn deletes_from_any_character_boundary_never_panic(
            text in "\\PC{0,16}",
            cursor in 0usize..80,
            forward in any::<bool>(),
        ) {
            let mut buffer = at(&text, cursor);
            if forward { buffer.delete_forward(); } else { buffer.delete_backward(); }
            sound(&buffer)?;
            buffer.delete_to(buffer.previous_word_start(buffer.cursor()));
            sound(&buffer)?;
        }

        #[test]
        fn every_edit_keeps_selection_and_marks_on_character_boundaries(
            ops in proptest::collection::vec(op(), 0..24),
            max in proptest::option::of(0usize..12),
        ) {
            let mut buffer = TextBuffer::new("");
            buffer.set_max_len(max);
            for op in &ops {
                run(&mut buffer, op);
                sound(&buffer)?;
                if let Some(max) = max {
                    prop_assert!(buffer.grapheme_count() <= max);
                }
            }
        }

        #[test]
        fn undoing_everything_then_redoing_everything_restores_each_end(
            ops in proptest::collection::vec(op(), 0..24),
        ) {
            let mut buffer = TextBuffer::new("seed");
            for op in &ops {
                run(&mut buffer, op);
            }
            buffer.unmark();
            let end = (buffer.text().to_string(), buffer.selection(), buffer.reversed());
            while buffer.undo() {
                sound(&buffer)?;
            }
            prop_assert_eq!(buffer.text(), "seed");
            while buffer.redo() {
                sound(&buffer)?;
            }
            prop_assert_eq!((buffer.text().to_string(), buffer.selection(), buffer.reversed()), end);
        }

        #[test]
        fn one_undo_restores_the_exact_state_before_an_isolated_edit(
            seed in text(),
            select in (0usize..30, 0usize..30),
            insert in text(),
        ) {
            let mut buffer = TextBuffer::new(seed);
            buffer.select(select.0..select.1, select.0 > select.1);
            let before = buffer.clone();
            if buffer.replace(None, &insert) && buffer.can_undo() {
                buffer.undo();
                prop_assert_eq!(buffer.text(), before.text());
                prop_assert_eq!(buffer.selection(), before.selection());
                prop_assert_eq!(buffer.reversed(), before.reversed());
            }
        }
    }
}
