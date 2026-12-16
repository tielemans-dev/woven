#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Condition {
    Contains,
    Is,
    Site,
}

impl Condition {
    pub const ALL: [Condition; 3] = [Condition::Contains, Condition::Is, Condition::Site];

    pub fn title(self) -> &'static str {
        match self {
            Condition::Contains => "URL contains",
            Condition::Is => "URL is equal to",
            Condition::Site => "Site and subdomains",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Condition::Contains => "contains",
            Condition::Is => "is",
            Condition::Site => "site",
        }
    }
}

pub const LITTLE: u64 = u64::MAX;

pub const FRONT: u64 = u64::MAX - 1;

#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub condition: Condition,
    pub text: String,
    pub space: u64,
}

impl Rule {
    pub fn site(text: &str, space: u64) -> Option<Rule> {
        let input = text.trim().strip_suffix('.').unwrap_or(text.trim());
        if input.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return None;
        }
        let host = url::Host::parse(input).ok()?;
        if let url::Host::Domain(name) = &host {
            if name.len() > 253
                || name.split('.').any(|label| {
                    label.is_empty()
                        || label.len() > 63
                        || label.starts_with('-')
                        || label.ends_with('-')
                        || !label
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
                })
            {
                return None;
            }
        }
        Some(Self {
            condition: Condition::Site,
            text: host.to_string(),
            space,
        })
    }

    pub fn matches_site(&self, host: &str) -> bool {
        let host = host.strip_suffix('.').unwrap_or(host);
        self.condition == Condition::Site
            && !self.text.is_empty()
            && (host == self.text
                || host
                    .strip_suffix(&self.text)
                    .is_some_and(|prefix| prefix.ends_with('.')))
    }

    pub fn matches(&self, url: &str) -> bool {
        match self.condition {
            Condition::Contains => {
                let text = bare(&self.text);
                !text.is_empty() && bare(url).contains(&text)
            }
            Condition::Is => {
                let text = host_and_path(&self.text);
                !text.is_empty() && host_and_path(url) == text
            }
            Condition::Site => url::Url::parse(url).is_ok_and(|url| {
                matches!(url.scheme(), "http" | "https")
                    && url.host_str().is_some_and(|host| self.matches_site(host))
            }),
        }
    }
}

fn bare(url: &str) -> String {
    let url = url.trim().to_lowercase();
    let rest = match url.split_once("://") {
        Some((scheme, rest)) if is_scheme(scheme) => rest,
        _ => &url,
    };
    rest.strip_prefix("www.").unwrap_or(rest).to_string()
}

fn is_scheme(text: &str) -> bool {
    let mut chars = text.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

fn host_and_path(url: &str) -> String {
    let rest = bare(url);
    let rest = &rest[..rest.find(['?', '#']).unwrap_or(rest.len())];
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    let host = host.strip_prefix("www.").unwrap_or(host);
    format!("{host}{}", path.trim_end_matches('/'))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn new_site_rules_use_domain_boundaries_and_never_look_in_paths_or_credentials() {
        let rule = Rule::site("  ExamplE.com. ", FRONT).unwrap();
        assert_eq!(rule.text, "example.com");
        for url in [
            "https://example.com/a?b",
            "http://docs.example.com:8821/",
            "https://EXAMPLE.COM./",
        ] {
            assert!(rule.matches(url), "{url}");
        }
        for url in [
            "https://notexample.com/",
            "https://example.com.elsewhere.test/",
            "https://example.com@elsewhere.test/",
            "https://elsewhere.test/?next=example.com",
            "file://example.com/v",
        ] {
            assert!(!rule.matches(url), "{url}");
        }
        for invalid in [
            "",
            ".",
            "*.example.com",
            "host..test",
            "foo bar",
            "foo/path",
            "example.com?frag",
            "a@b",
            "foo:80",
            "https://foo",
        ] {
            assert!(Rule::site(invalid, FRONT).is_none(), "{invalid}");
        }
        let rule = Rule::site("bücher.example", 1).unwrap();
        assert!(rule.matches("https://xn--bcher-kva.example/"));
        assert!(Rule::site("[::1]", 1).unwrap().matches("http://[::1]:8000"));
    }
}
