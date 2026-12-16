use super::{Agents, BTreeMap, Book, Tokens};
use sha2::{Digest, Sha256};

fn key(card: &str) -> String {
    format!("{:x}", Sha256::digest(card.as_bytes()))
}

fn totals(
    book: &Book,
    selected: &BTreeMap<String, &str>,
) -> BTreeMap<String, (Tokens, Option<u128>)> {
    let mut totals = BTreeMap::new();
    for (row, counts) in book.rows() {
        let Some(&agent) = row.routine.as_ref().and_then(|id| selected.get(id)) else {
            continue;
        };
        let (tokens, price) = totals
            .entry(agent.to_owned())
            .or_insert((Tokens::default(), Some(0u128)));
        tokens.add(*counts);
        *price =
            price.and_then(|total| total.checked_add(book.rule(&row.target).estimate(*counts)?));
    }
    totals
}

impl Agents {
    pub(super) fn routine_usage_key(&self, agent: &str) -> Option<String> {
        self.tasks.kept.of(agent).map(|row| key(row.card.as_str()))
    }

    pub(crate) fn routine_usage<'a>(
        &self,
        space: u64,
        tasks: impl Iterator<Item = &'a str>,
    ) -> BTreeMap<String, (Tokens, Option<u128>)> {
        let selected = tasks
            .filter(|id| {
                self.task_in_profile(id, space)
                    && self
                        .task(id)
                        .is_some_and(|t| !t.private() && t.labels.restricted && !t.deleted)
            })
            .filter_map(|id| Some((self.routine_usage_key(id)?, id)))
            .collect();
        totals(&self.tasks.usage.0.lock().unwrap(), &selected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::usage::{Rule, Usage};
    use serde_json::json;

    #[test]
    fn retained_run_costs_follow_the_card_not_a_reused_label() {
        let key_a = key("synthetic-card-a");
        let key_b = key("synthetic-card-b");
        let usage = Usage::read(&json!([
            [
                "2026-04-04",
                "Test",
                "alpha",
                1,
                15,
                20,
                "one",
                "Routine 1",
                0,
                0,
                0,
                key_a
            ],
            [
                "2026-04-04",
                "Test",
                "alpha",
                1,
                65,
                41,
                "one",
                "Routine 1",
                0,
                0,
                0,
                key_b
            ],
            [
                "2026-04-05",
                "Test",
                "beta",
                2,
                3,
                7,
                "two",
                "Routine 1",
                0,
                0,
                0,
                key_a
            ],
            ["2026-04-06", "Test", "beta", 1, 3, 7, "two", "Routine 1"],
            [
                "2026-04-07",
                "Test",
                "beta",
                1,
                3,
                7,
                "two",
                "Other tasks",
                0,
                0,
                0,
                "invalid"
            ]
        ]));
        let selected = BTreeMap::from([(key_a.clone(), "first")]);
        let prices = |rates| Rule {
            rates: Some(rates),
            ..Default::default()
        };
        usage
            .set(("one".into(), "alpha".into()), prices((2, 4)))
            .unwrap();
        let book = usage.0.lock().unwrap().clone();
        let (calls, estimate) = totals(&book, &selected)["first"];
        assert_eq!((calls.calls, calls.input, calls.output), (3, 18, 27));
        assert_eq!(estimate, None);
        usage
            .set(("two".into(), "beta".into()), prices((9, 10)))
            .unwrap();
        let restored = Usage::read(&usage.saved());
        let book = restored.0.lock().unwrap();
        assert_eq!(totals(&book, &selected)["first"].1, Some(207));
        assert!(!book.csv().contains(&key_a));
        assert!(!book.csv().contains(&key_b));
        assert!(!usage.saved().to_string().contains("synthetic-card-a"));
        assert!(totals(&book, &BTreeMap::new()).is_empty());
        drop(book);
        restored.clear().unwrap();
        assert!(totals(&restored.0.lock().unwrap(), &selected).is_empty());
    }
}
