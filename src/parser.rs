use anyhow::{anyhow, bail, Result};
use std::collections::HashSet;

use crate::vars::{AutoVars, Vars};

#[derive(Debug, Clone)]
pub struct Rule {
    pub targets: Vec<String>,
    pub prereqs: Vec<String>,
    pub order_only: Vec<String>,
    pub recipes: Vec<String>,
    pub is_pattern: bool,
    pub line: usize,
}

#[derive(Debug, Default)]
pub struct Parsed {
    pub rules: Vec<Rule>,
    pub vars: Vars,
    pub phony: HashSet<String>,
    pub first_target: Option<String>,
}

pub fn parse(content: &str) -> Result<Parsed> {
    let mut p = Parsed::default();
    let mut current: Option<usize> = None;

    for (i, raw) in content.lines().enumerate() {
        let lineno = i + 1;
        let line = raw.trim_end_matches('\r');

        if line.trim().is_empty() {
            current = None;
            continue;
        }
        if line.trim_start().starts_with('#') {
            continue;
        }

        // Recipe line: leading whitespace.
        if line.starts_with(' ') || line.starts_with('\t') {
            let recipe = line.trim_start().to_string();
            match current {
                Some(idx) => p.rules[idx].recipes.push(recipe),
                None => bail!("line {}: recipe without a rule: {:?}", lineno, recipe),
            }
            continue;
        }

        current = None;

        let line = strip_comment(line).trim().to_string();
        if line.is_empty() {
            continue;
        }

        // .PHONY: a b c
        if let Some(rest) = line.strip_prefix(".PHONY") {
            let rest = rest.trim_start_matches(':').trim();
            for t in split_tokens(rest) {
                p.phony.insert(t);
            }
            continue;
        }

        // include / -include (MVP: recorded but not yet processed)
        if line.starts_with("-include ") || line.starts_with("include ") {
            continue;
        }

        // Variable assignment?
        if let Some((pos, op)) = find_assign_op(&line) {
            let name = line[..pos].trim();
            let value = line[pos + op.len()..].trim();
            if is_valid_var_name(name) {
                match op {
                    "=" => p.vars.set_recursive(name, value.to_string()),
                    ":=" => {
                        let expanded = p.vars.expand(value, &AutoVars::default());
                        p.vars.set_simple(name, expanded);
                    }
                    "?=" => p.vars.set_default(name, value.to_string()),
                    "+=" => p.vars.append(name, value.to_string()),
                    _ => unreachable!(),
                }
                continue;
            }
        }

        // Rule: target(s): prereqs [| order-only]
        let (lhs, rhs) = line.split_once(':').ok_or_else(|| {
            anyhow!(
                "line {}: expected 'target: prereqs' or an assignment, got {:?}",
                lineno,
                line
            )
        })?;

        let targets = split_tokens(lhs);
        if targets.is_empty() {
            bail!("line {}: rule has no targets", lineno);
        }

        let (normal_part, order_part) = match rhs.split_once('|') {
            Some((a, b)) => (a, Some(b)),
            None => (rhs, None),
        };

        let prereqs = split_tokens(normal_part);
        let order_only = order_part.map(split_tokens).unwrap_or_default();

        let is_pattern =
            targets.iter().any(|t| t.contains('%')) || prereqs.iter().any(|t| t.contains('%'));

        if p.first_target.is_none() {
            for t in &targets {
                if !t.starts_with('.') {
                    p.first_target = Some(t.clone());
                    break;
                }
            }
        }

        p.rules.push(Rule {
            targets,
            prereqs,
            order_only,
            recipes: Vec::new(),
            is_pattern,
            line: lineno,
        });
        current = Some(p.rules.len() - 1);
    }

    Ok(p)
}

fn is_valid_var_name(s: &str) -> bool {
    !s.is_empty() && !s.chars().any(|c| c.is_whitespace() || c == ':')
}

/// Find the first assignment operator, being careful not to match the `=`
/// inside `:=`, `?=`, `+=`, `!=`, `<=`, `>=`.
fn find_assign_op(line: &str) -> Option<(usize, &'static str)> {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b':' && i + 1 < bytes.len() && bytes[i + 1] == b'=' {
            return Some((i, ":="));
        }
        if c == b'?' && i + 1 < bytes.len() && bytes[i + 1] == b'=' {
            return Some((i, "?="));
        }
        if c == b'+' && i + 1 < bytes.len() && bytes[i + 1] == b'=' {
            return Some((i, "+="));
        }
        if c == b'=' {
            let prev = if i > 0 { bytes[i - 1] } else { 0 };
            if !matches!(prev, b':' | b'?' | b'+' | b'!' | b'<' | b'>') {
                return Some((i, "="));
            }
        }
        i += 1;
    }
    None
}

/// Strip `# ...` comments, respecting quotes and only when `#` is preceded by
/// whitespace or is at the start.
fn strip_comment(line: &str) -> &str {
    let mut in_quote: Option<char> = None;
    let bytes = line.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        let c = b as char;
        match in_quote {
            Some(q) => {
                if c == q {
                    in_quote = None;
                }
            }
            None => {
                if c == '"' || c == '\'' {
                    in_quote = Some(c);
                } else if c == '#' && (i == 0 || (bytes[i - 1] as char).is_whitespace()) {
                    return &line[..i];
                }
            }
        }
    }
    line
}

/// Split on whitespace, respecting single/double quotes so filenames with
/// spaces work: `my file.txt` -> one token, or `"my file.txt"`.
fn split_tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quote: Option<char> = None;
    let mut had_token = false;

    for ch in s.chars() {
        match in_quote {
            Some(q) => {
                if ch == q {
                    in_quote = None;
                } else {
                    cur.push(ch);
                }
            }
            None => {
                if ch == '"' || ch == '\'' {
                    in_quote = Some(ch);
                    had_token = true;
                } else if ch.is_whitespace() {
                    if had_token || !cur.is_empty() {
                        out.push(std::mem::take(&mut cur));
                        had_token = false;
                    }
                } else {
                    cur.push(ch);
                    had_token = true;
                }
            }
        }
    }
    if had_token || !cur.is_empty() {
        out.push(cur);
    }
    out
}
