use serde::Deserialize;

#[derive(Clone, Debug)]
pub(super) struct Evidence {
    pub source: usize,
    pub text: String,
}

#[derive(Debug)]
pub(super) struct Finding {
    pub claim: String,
    pub citations: Vec<usize>,
    pub disagreement: bool,
}

fn object<T: serde::de::DeserializeOwned>(content: &str) -> Result<T, &'static str> {
    let s = content.trim();
    let body = s
        .strip_prefix("```json")
        .or_else(|| s.strip_prefix("```"))
        .and_then(|b| b.strip_suffix("```"))
        .unwrap_or(s);
    serde_json::from_str(body)
        .map_err(|_| "The model didn’t return a structured answer. Try again or change models.")
}
fn clean(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn plain(text: &str) -> bool {
    !text
        .chars()
        .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}

pub(super) fn excerpts(
    source: usize,
    article: &str,
    content: &str,
) -> Result<Vec<Evidence>, &'static str> {
    #[derive(Deserialize)]
    struct Summary {
        quotes: Vec<String>,
    }
    let output: Summary = object(content)?;
    let body = clean(article);
    let mut list = Vec::new();
    if output.quotes.len() > 3 {
        return Err("Too many excerpts. Try again with a more specific question.");
    }
    for quote in output.quotes {
        let text = clean(&quote);
        if !(8..=320).contains(&text.len()) || !plain(&text) || !body.contains(&text) {
            return Err(concat!(
                "An excerpt didn’t match the page. ",
                env!("PRODUCT_TITLE"),
                " left it out. Retry or choose another source."
            ));
        }
        if !list.iter().any(|e: &Evidence| e.text == text) {
            list.push(Evidence { source, text });
        }
    }
    Ok(list)
}

pub(super) fn compare(question: &str, quotes: &[Evidence]) -> Result<String, &'static str> {
    if quotes
        .first()
        .is_none_or(|first| quotes.iter().all(|q| q.source == first.source))
    {
        return Err("Fewer than two tabs had matching excerpts. Choose different sources.");
    }
    let evidence: Vec<_> = quotes
        .iter()
        .enumerate()
        .map(|(i, e)| serde_json::json!({"id":i+1,"source":e.source+1,"quote":e.text}))
        .collect();
    Ok(serde_json::json!({"question":question,"evidence":evidence}).to_string())
}

pub(super) fn findings(quotes: &[Evidence], content: &str) -> Result<Vec<Finding>, &'static str> {
    #[derive(Deserialize)]
    struct Answer {
        findings: Vec<Claim>,
    }
    #[derive(Deserialize)]
    struct Claim {
        claim: String,
        evidence: Vec<usize>,
        disagreement: bool,
    }
    let Answer { findings } = object(content)?;
    if findings.is_empty() || findings.len() > 8 {
        return Err("The comparison needs one to eight findings. Retry the comparison.");
    }
    let mut list = Vec::new();
    for source in findings {
        let claim = clean(&source.claim);
        if claim.is_empty() || claim.len() > 500 || !plain(&claim) || claim.contains(['[', ']']) {
            return Err(
                "A finding is empty, too long or contains its own citations. Retry the comparison.",
            );
        }
        let mut citations = Vec::new();
        for id in source.evidence {
            if id == 0 || id > quotes.len() {
                return Err("The model cited an unknown excerpt. Retry the comparison.");
            }
            if !citations.contains(&id) {
                citations.push(id);
            }
        }
        if citations.is_empty() {
            return Err("A finding had no source. Retry the comparison.");
        }
        let finding = Finding {
            claim,
            citations,
            disagreement: source.disagreement,
        };
        if finding.disagreement && !finding.cross_checked(quotes) {
            return Err("A disagreement needs both sources. Retry the comparison.");
        }
        list.push(finding);
    }
    Ok(list)
}

impl Finding {
    pub fn cross_checked(&self, quotes: &[Evidence]) -> bool {
        let first = quotes[self.citations[0] - 1].source;
        self.citations
            .iter()
            .any(|id| quotes[id - 1].source != first)
    }
    pub fn label(&self, quotes: &[Evidence]) -> &'static str {
        if self.disagreement {
            "Sources disagree"
        } else if self.cross_checked(quotes) {
            "Multiple sources"
        } else {
            "Single source"
        }
    }
    pub fn numbered(&self) -> String {
        let citations = self
            .citations
            .iter()
            .map(|i| format!("[{i}]"))
            .collect::<Vec<_>>()
            .join(" ");
        format!("{}  {citations}", self.claim)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checks_exact_quotes_without_treating_model_text_as_a_link() {
        let text = "Visitors travel\nby ferry. Entry at 15.30.";
        let q = excerpts(
            0,
            text,
            r#"{"quotes":["Visitors travel by ferry.","Entry at 15.30."]}"#,
        )
        .unwrap();
        assert_eq!(q[1].text, "Entry at 15.30.");
        assert!(compare("When?", &q).is_err());
        assert!(excerpts(1, text, r#"{"quotes":["Entry at 14.30."]}"#).is_err());
        assert!(excerpts(1, text, r#"{"quotes":["at"]}"#).is_err());
        assert!(excerpts(1, text, "no sources").is_err());
        let mut both = q.clone();
        both.extend(
            excerpts(
                1,
                "The doors open at 14.30.",
                r#"{"quotes":["doors open at 14.30."]}"#,
            )
            .unwrap(),
        );
        assert!(compare("When?", &both).unwrap().contains("\"source\":2"));
        let answer=findings(&both,r#"{"findings":[{"claim":"Different start times","evidence":[2,3,3],"disagreement":true}]}"#).unwrap();
        assert_eq!(answer[0].numbered(), "Different start times  [2] [3]");
        assert_eq!(answer[0].label(&both), "Sources disagree");
    }

    #[test]
    fn rejects_invented_or_ambiguous_evidence() {
        let q = excerpts(
            0,
            "Monday morning. Tuesday morning.",
            r#"{"quotes":["Monday morning","Tuesday morning"]}"#,
        )
        .unwrap();
        for ids in [vec![0], vec![1, 3], vec![1, 2], vec![]] {
            let value = serde_json::json!({"findings":[{"claim":"When","evidence":ids,"disagreement":true}]});
            assert!(findings(&q, &value.to_string()).is_err());
        }
        assert!(
            findings(
                &q,
                r#"{"findings":[{"claim":"Unsupported [9]","evidence":[1],"disagreement":false}]}"#
            )
            .is_err()
        );
    }
}
