use std::collections::{BTreeMap, BTreeSet};

const MAX_STEPS: usize = 64;

#[derive(Default)]
pub struct Env {
    values: BTreeMap<String, String>,
}

impl Env {
    pub fn parse(text: &str) -> Env {
        let mut values = BTreeMap::new();
        for line in text.lines() {
            let Some((name, value)) = line.split_once('=') else {
                continue;
            };
            if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                continue;
            }
            values.insert(name.to_string(), unquote(value).to_string());
        }
        Env { values }
    }

    pub fn value(&self, name: &str) -> String {
        self.resolve(name, &mut Vec::new())
    }

    fn resolve(&self, name: &str, visiting: &mut Vec<String>) -> String {
        if visiting.iter().any(|seen| seen == name) {
            return String::new();
        }
        let mut value = self.values.get(name).cloned().unwrap_or_default();
        visiting.push(name.to_string());
        for _ in 0..MAX_STEPS {
            let Some(reference) = references(&value).into_iter().next() else {
                break;
            };
            if reference == name {
                break;
            }
            let pattern = format!("${{{reference}}}");
            let replacement = self.resolve(&reference, visiting);
            if replacement.contains(&pattern) {
                break;
            }
            value = value.replace(&pattern, &replacement);
        }
        visiting.pop();
        value
    }
}

fn unquote(value: &str) -> &str {
    for quote in ['"', '\''] {
        if value.len() >= 2 && value.starts_with(quote) && value.ends_with(quote) {
            return &value[1..value.len() - 1];
        }
    }
    value
}

pub fn references(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        let after = &rest[start + 2..];
        let length = after
            .bytes()
            .take_while(|b| b.is_ascii_uppercase() || *b == b'_')
            .count();
        if length > 0 && after[length..].starts_with('}') {
            found.push(after[..length].to_string());
        }
        rest = after;
    }
    found
}

pub fn included_compose_files(compose: &str) -> Vec<String> {
    compose
        .lines()
        .filter_map(|line| line.strip_prefix("  - "))
        .filter(|path| {
            !path.is_empty()
                && path.ends_with("compose.yaml")
                && !path.contains(' ')
                && !path.contains('#')
        })
        .map(str::to_string)
        .collect()
}

pub fn required_variables<'a>(texts: impl IntoIterator<Item = &'a str>) -> BTreeSet<String> {
    texts.into_iter().flat_map(references).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_double_and_single_quotes() {
        let env = Env::parse("A=\"one two\"\nB='three'\nC=\"unbalanced\n");
        assert_eq!(env.value("A"), "one two");
        assert_eq!(env.value("B"), "three");
        assert_eq!(env.value("C"), "\"unbalanced");
    }

    #[test]
    fn keeps_the_last_definition_and_everything_after_the_first_equal() {
        let env = Env::parse("A=first\nA=second=part\n");
        assert_eq!(env.value("A"), "second=part");
    }

    #[test]
    fn resolves_references_recursively() {
        let env =
            Env::parse("POOL=/mnt/tank\nDATA=${POOL}/data\nMEDIA=\"${DATA}/media ${POOL}\"\n");
        assert_eq!(env.value("MEDIA"), "/mnt/tank/data/media /mnt/tank");
    }

    #[test]
    fn a_missing_reference_becomes_empty() {
        let env = Env::parse("A=${NOPE}/x\n");
        assert_eq!(env.value("A"), "/x");
        assert_eq!(env.value("MISSING"), "");
    }

    #[test]
    fn a_self_reference_is_left_alone_and_a_cycle_ends() {
        let env = Env::parse("A=x${A}\nB=${C}\nC=${B}\n");
        assert_eq!(env.value("A"), "x${A}");
        assert_eq!(env.value("B"), "");
    }

    #[test]
    fn ignores_comments_and_lines_without_a_name() {
        let env = Env::parse("# A=1\n  B=2\nC=3\n=4\n");
        assert_eq!(env.value("A"), "");
        assert_eq!(env.value("B"), "");
        assert_eq!(env.value("C"), "3");
    }

    #[test]
    fn finds_only_plain_references() {
        assert_eq!(
            references("${A} ${B:-x} ${c} ${D_E}$F ${"),
            vec!["A".to_string(), "D_E".to_string()]
        );
    }

    #[test]
    fn lists_the_included_compose_files_but_not_the_commented_ones() {
        let compose = "include:\n  - services/a/compose.yaml\n  # - services/b/compose.yaml\n  - services/c/compose.yaml # off\n    - nested/compose.yaml\n";
        assert_eq!(
            included_compose_files(compose),
            vec!["services/a/compose.yaml"]
        );
    }

    #[test]
    fn collects_the_required_variables_once() {
        let required = required_variables(["${B} ${A}", "${A:-x} ${C}"]);
        assert_eq!(
            required.into_iter().collect::<Vec<_>>(),
            vec!["A", "B", "C"]
        );
    }
}
