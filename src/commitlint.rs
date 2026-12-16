//! Rules from the project's commitlint config, so a generated message passes
//! the project's commit-msg check. The config is read as text: each known
//! rule is found by name and its [level, when, value] array is parsed. That
//! covers JSON, YAML flow arrays and JS/TS configs without running JavaScript.

use std::path::Path;
use std::sync::OnceLock;

/// Where commitlint looks for its config, in its own order (after the
/// "commitlint" key of package.json).
const CONFIG_FILES: &[&str] = &[
    ".commitlintrc",
    ".commitlintrc.json",
    ".commitlintrc.yaml",
    ".commitlintrc.yml",
    ".commitlintrc.js",
    ".commitlintrc.cjs",
    ".commitlintrc.mjs",
    ".commitlintrc.ts",
    ".commitlintrc.cts",
    "commitlint.config.js",
    "commitlint.config.cjs",
    "commitlint.config.mjs",
    "commitlint.config.ts",
    "commitlint.config.cts",
];

/// Types of @commitlint/config-conventional.
const CONVENTIONAL_TYPES: &[&str] = &[
    "build", "chore", "ci", "docs", "feat", "fix", "perf", "refactor", "revert", "style", "test",
];

const RULE_NAMES: &[&str] = &[
    "type-enum",
    "scope-enum",
    "scope-empty",
    "header-max-length",
    "subject-max-length",
    "body-max-line-length",
    "subject-case",
    "header-case",
    "subject-full-stop",
];

/// The rules aicommit can follow, as found in the config.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rules {
    /// The config file the rules come from.
    pub source: String,
    pub types: Option<Vec<String>>,
    pub scopes: Option<Vec<String>>,
    /// Some(true): a scope is required; Some(false): scopes are not allowed.
    pub scope_required: Option<bool>,
    pub header_max: Option<usize>,
    pub subject_max: Option<usize>,
    pub body_max_line: Option<usize>,
    /// As "must be lower-case" or "must not be upper-case or pascal-case".
    pub subject_case: Option<String>,
    pub header_case: Option<String>,
    /// The character the subject must not end with.
    pub subject_full_stop: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
enum Val {
    Num(f64),
    Str(String),
    /// An unquoted word that is not a number: a string in YAML, a name in JS.
    Word(String),
    List(Vec<Val>),
}

/// The rules of the repository aicommit runs in, read once per run.
pub fn rules() -> Option<&'static Rules> {
    static RULES: OnceLock<Option<Rules>> = OnceLock::new();
    RULES
        .get_or_init(|| crate::settings::project_root().and_then(|root| load(&root)))
        .as_ref()
}

/// Reads the first commitlint config in root, as commitlint would pick it.
pub fn load(root: &Path) -> Option<Rules> {
    if let Ok(text) = std::fs::read_to_string(root.join("package.json")) {
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) {
            if let Some(config) = json.get("commitlint") {
                return Some(parse(&config.to_string(), "package.json"));
            }
        }
    }
    CONFIG_FILES.iter().find_map(|name| {
        std::fs::read_to_string(root.join(name))
            .ok()
            .map(|text| parse(&text, name))
    })
}

pub fn parse(text: &str, source: &str) -> Rules {
    let script = [".js", ".cjs", ".mjs", ".ts", ".cts"].iter().any(|ext| source.ends_with(ext));
    let mut rules = Rules { source: source.to_string(), ..Default::default() };
    if text.contains("config-conventional") {
        rules.types = Some(CONVENTIONAL_TYPES.iter().map(|t| t.to_string()).collect());
        rules.header_max = Some(100);
        rules.body_max_line = Some(100);
        rules.subject_case = Some("must not be sentence-case, start-case, pascal-case or upper-case".to_string());
        rules.subject_full_stop = Some(".".to_string());
    }
    for name in RULE_NAMES {
        if let Some(mut items) = find_rule(text, name) {
            if !script {
                items = words_to_strings(items);
            }
            apply(&mut rules, name, &items);
        }
    }
    rules
}

fn words_to_strings(items: Vec<Val>) -> Vec<Val> {
    items
        .into_iter()
        .map(|v| match v {
            Val::Word(w) => Val::Str(w),
            Val::List(l) => Val::List(words_to_strings(l)),
            other => other,
        })
        .collect()
}

/// A rule's [level, when, value]. Level 0 turns the rule off, which also drops
/// what an extended preset set. A value aicommit cannot read (a JS variable,
/// a function) leaves the rule as it was.
fn apply(rules: &mut Rules, name: &str, items: &[Val]) {
    let level = match items.first() {
        Some(Val::Num(n)) => *n as i64,
        Some(Val::Str(s) | Val::Word(s)) if s.ends_with("Error") => 2,
        Some(Val::Str(s) | Val::Word(s)) if s.ends_with("Warning") => 1,
        Some(Val::Str(s) | Val::Word(s)) if s.ends_with("Disabled") => 0,
        _ => return,
    };
    let always = !matches!(items.get(1), Some(Val::Str(s)) if s == "never");
    if level == 0 || (!always && !matches!(name, "scope-empty" | "subject-case" | "header-case" | "subject-full-stop")) {
        clear(rules, name);
        return;
    }
    let value = items.get(2);
    let number = match value {
        Some(Val::Num(n)) if *n > 0.0 => Some(*n as usize),
        _ => None,
    };
    match name {
        "type-enum" => set(&mut rules.types, strings(value)),
        "scope-enum" => set(&mut rules.scopes, strings(value)),
        "scope-empty" => rules.scope_required = Some(!always),
        "header-max-length" => set(&mut rules.header_max, number),
        "subject-max-length" => set(&mut rules.subject_max, number),
        "body-max-line-length" => set(&mut rules.body_max_line, number),
        "subject-case" => set(&mut rules.subject_case, case_rule(always, value)),
        "header-case" => set(&mut rules.header_case, case_rule(always, value)),
        "subject-full-stop" => match value {
            Some(Val::Str(s)) if !always => rules.subject_full_stop = Some(s.clone()),
            None if !always => rules.subject_full_stop = Some(".".to_string()),
            _ if always => rules.subject_full_stop = None,
            _ => {}
        },
        _ => {}
    }
}

fn set<T>(slot: &mut Option<T>, value: Option<T>) {
    if value.is_some() {
        *slot = value;
    }
}

fn clear(rules: &mut Rules, name: &str) {
    match name {
        "type-enum" => rules.types = None,
        "scope-enum" => rules.scopes = None,
        "scope-empty" => rules.scope_required = None,
        "header-max-length" => rules.header_max = None,
        "subject-max-length" => rules.subject_max = None,
        "body-max-line-length" => rules.body_max_line = None,
        "subject-case" => rules.subject_case = None,
        "header-case" => rules.header_case = None,
        "subject-full-stop" => rules.subject_full_stop = None,
        _ => {}
    }
}

fn strings(value: Option<&Val>) -> Option<Vec<String>> {
    let list: Vec<String> = match value? {
        Val::List(items) => items
            .iter()
            .filter_map(|v| match v {
                Val::Str(s) => Some(s.clone()),
                _ => None,
            })
            .collect(),
        Val::Str(s) => vec![s.clone()],
        Val::Num(_) | Val::Word(_) => return None,
    };
    (!list.is_empty()).then_some(list)
}

fn case_rule(always: bool, value: Option<&Val>) -> Option<String> {
    let cases = strings(value)?;
    let joined = match cases.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} or {}", rest.join(", "), last),
        _ => cases.join(""),
    };
    Some(format!("must {}be {}", if always { "" } else { "not " }, joined))
}

/// The [..] array after the first "name": in the text, parsed.
fn find_rule(text: &str, name: &str) -> Option<Vec<Val>> {
    let b = text.as_bytes();
    let mut from = 0;
    while let Some(pos) = text[from..].find(name) {
        let start = from + pos;
        from = start + name.len();
        let before = start.checked_sub(1).map(|i| b[i]);
        if before.is_some_and(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_') {
            continue;
        }
        let line = text[..start].rsplit('\n').next().unwrap_or("").trim_start();
        if line.starts_with("//") || line.starts_with('#') || line.starts_with('*') {
            continue;
        }
        let mut i = from;
        if i < b.len() && matches!(b[i], b'"' | b'\'' | b'`') {
            i += 1;
        }
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if b.get(i) != Some(&b':') {
            continue;
        }
        i += 1;
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if b.get(i) == Some(&b'[') {
            if let Some(items) = parse_list(b, &mut i) {
                return Some(items);
            }
        }
    }
    None
}

/// Parses a bracketed list of numbers, quoted strings, bare words and lists.
fn parse_list(b: &[u8], i: &mut usize) -> Option<Vec<Val>> {
    *i += 1;
    let mut items = Vec::new();
    loop {
        while *i < b.len() && (b[*i].is_ascii_whitespace() || b[*i] == b',') {
            *i += 1;
        }
        match *b.get(*i)? {
            b']' => {
                *i += 1;
                return Some(items);
            }
            b'[' => items.push(Val::List(parse_list(b, i)?)),
            quote @ (b'"' | b'\'' | b'`') => {
                let start = *i + 1;
                let len = b[start..].iter().position(|&c| c == quote)?;
                items.push(Val::Str(String::from_utf8_lossy(&b[start..start + len]).into_owned()));
                *i = start + len + 1;
            }
            _ => {
                let start = *i;
                while *i < b.len() && !matches!(b[*i], b',' | b']' | b'[') && !b[*i].is_ascii_whitespace() {
                    *i += 1;
                }
                if *i == start {
                    return None;
                }
                let word = String::from_utf8_lossy(&b[start..*i]).into_owned();
                items.push(match word.parse::<f64>() {
                    Ok(n) => Val::Num(n),
                    Err(_) => Val::Word(word),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_json_rules() {
        let r = parse(
            r#"{"rules": {"type-enum": [2, "always", ["feat", "fix", "deps"]], "header-max-length": [2, "always", 50], "scope-empty": [2, "never"], "subject-case": [2, "always", "lower-case"]}}"#,
            ".commitlintrc.json",
        );
        assert_eq!(r.types, Some(vec!["feat".into(), "fix".into(), "deps".into()]));
        assert_eq!(r.header_max, Some(50));
        assert_eq!(r.scope_required, Some(true));
        assert_eq!(r.subject_case.as_deref(), Some("must be lower-case"));
        assert_eq!(r.source, ".commitlintrc.json");
    }

    #[test]
    fn reads_js_and_yaml_configs() {
        let js = "import { RuleConfigSeverity } from '@commitlint/types';\nexport default {\n  extends: ['@commitlint/config-conventional'],\n  rules: {\n    'scope-enum': [RuleConfigSeverity.Error, 'always', ['api', 'ui']],\n    'subject-case': [0],\n    'body-max-line-length': [1, 'always', 72],\n  },\n};\n";
        let r = parse(js, "commitlint.config.ts");
        assert_eq!(r.types.as_ref().map(|t| t.len()), Some(11));
        assert_eq!(r.scopes, Some(vec!["api".into(), "ui".into()]));
        assert_eq!(r.subject_case, None);
        assert_eq!(r.body_max_line, Some(72));
        assert_eq!(r.header_max, Some(100));

        let yaml = "rules:\n  type-enum: [2, always, [feat, fix]]\n  subject-full-stop: [2, never, '!']\n  header-case: [2, never, [upper-case, pascal-case]]\n";
        let r = parse(yaml, ".commitlintrc.yml");
        assert_eq!(r.types, Some(vec!["feat".into(), "fix".into()]));
        assert_eq!(r.subject_full_stop.as_deref(), Some("!"));
        assert_eq!(r.header_case.as_deref(), Some("must not be upper-case or pascal-case"));
    }

    #[test]
    fn ignores_names_that_only_contain_a_rule() {
        let r = parse("{\"my-type-enum\": [2, \"always\", [\"x\"]], \"note\": \"type-enum\"}", "x");
        assert_eq!(r.types, None);
    }

    #[test]
    fn skips_comments_and_values_it_cannot_read() {
        let js = "const types = ['a'];\nmodule.exports = {\n  extends: ['@commitlint/config-conventional'],\n  rules: {\n    // 'header-max-length': [2, 'always', 20],\n    'type-enum': [2, 'always', types],\n    'header-max-length': [RuleConfigSeverity.Disabled],\n  },\n};\n";
        let r = parse(js, "commitlint.config.js");
        assert_eq!(r.types.as_ref().map(|t| t.len()), Some(11));
        assert_eq!(r.header_max, None);
    }

    #[test]
    fn loads_package_json_first() {
        let dir = std::env::temp_dir().join(format!("aicommit-commitlint-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(".commitlintrc.json"), "{\"rules\": {\"type-enum\": [2, \"always\", [\"file\"]]}}").unwrap();
        assert_eq!(load(&dir).unwrap().types, Some(vec!["file".to_string()]));
        std::fs::write(dir.join("package.json"), "{\"name\": \"x\", \"commitlint\": {\"rules\": {\"type-enum\": [2, \"always\", [\"pkg\"]]}}}").unwrap();
        let r = load(&dir).unwrap();
        assert_eq!((r.source.as_str(), r.types), ("package.json", Some(vec!["pkg".to_string()])));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(load(&dir), None);
    }
}
