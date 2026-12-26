/* file on the syntax of make */

use crate::ir::{Parsed, Rule, TargetVarOp};
use crate::vars::{AutoVars, Vars};
use anyhow::{anyhow, bail, Result};

pub fn parse(content: &str) -> Result<Parsed> {
    parse_inner(content, 0)
}

fn parse_inner(content: &str, depth: usize) -> Result<Parsed> {
    if depth > 20 {
        bail!("include depth exceeded");
    }
    let mut p = Parsed::default();
    let mut conds: Vec<CondFrame> = Vec::new();
    let mut current: Option<usize> = None;

    let lines: Vec<&str> = content.lines().collect();
    let mut i = 0;

    while i < lines.len() {
        let ln = i + 1;
        let line = lines[i].trim_end_matches('\r');
        i += 1;

        if line.trim().is_empty() {
            current = None;
            continue;
        }

        // Recipe line (only if indented AND we have an active rule)
        if (line.starts_with(' ') || line.starts_with('\t')) && current.is_some() {
            if !all_active(&conds) {
                continue;
            }
            let r = line.trim_start().to_string();
            p.rules[current.unwrap()].recipes.push(r);
            continue;
        }
        current = None;

        let stripped = strip_comment(line).trim().to_string();
        if stripped.is_empty() {
            continue;
        }

        // Conditional directives
        if let Some(d) = cond_directive(&stripped, &p.vars) {
            apply_cond(d, &mut conds, ln)?;
            continue;
        }
        if !all_active(&conds) {
            // Still need to consume `define ... endef` blocks even when inactive
            if stripped.starts_with("define ") || stripped == "define" {
                while i < lines.len() && lines[i].trim() != "endef" {
                    i += 1;
                }
                if i < lines.len() {
                    i += 1;
                }
            }
            continue;
        }

        // define NAME ... endef
        if stripped.starts_with("define ") || stripped == "define" {
            let name = stripped.strip_prefix("define").unwrap_or("").trim();
            let mut value = String::new();
            while i < lines.len() {
                let l = lines[i].trim_end_matches('\r');
                if l.trim() == "endef" {
                    i += 1;
                    break;
                }
                if !value.is_empty() {
                    value.push('\n');
                }
                value.push_str(l);
                i += 1;
            }
            if !name.is_empty() {
                p.vars.set_recursive(name, value);
            }
            continue;
        }

        // $(eval EXPR) on its own line
        if stripped.starts_with("$(eval ") && stripped.ends_with(')') {
            let inner = &stripped[7..stripped.len() - 1];
            let expanded = p.vars.expand(inner, &AutoVars::default());
            if !expanded.trim().is_empty() {
                let sub = parse_inner(&expanded, depth + 1)?;
                merge(&mut p, sub);
            }
            continue;
        }

        if let Some(rest) = stripped.strip_prefix(".cost ") {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            if parts.len() >= 3 {
                if let (Ok(t), Ok(m)) = (parts[1].parse::<f32>(), parts[2].parse::<f32>()) {
                    p.costs.insert(parts[0].to_string(), (t, m));
                }
            }
            continue;
        }

        // .PHONY
        if let Some(rest) = stripped.strip_prefix(".PHONY") {
            for t in split_tokens(rest.trim_start_matches(':').trim()) {
                p.phony.insert(t);
            }
            continue;
        }

        // vpath pattern dir1:dir2
        if let Some(rest) = stripped.strip_prefix("vpath ") {
            let rest = rest.trim();
            let (pat, dirs) = match rest.split_once(char::is_whitespace) {
                Some((a, b)) => (a.trim(), b.trim()),
                None => (rest, ""),
            };
            let dirs: Vec<String> = dirs
                .split(':')
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect();
            if !pat.is_empty() {
                p.vpath_rules.push((pat.to_string(), dirs));
            }
            continue;
        }

        // include / -include
        if stripped.starts_with("include ") || stripped.starts_with("-include ") {
            let (silent, rest) = if let Some(r) = stripped.strip_prefix("-include ") {
                (true, r)
            } else {
                (false, stripped.strip_prefix("include ").unwrap())
            };
            let expanded = p.vars.expand(rest.trim(), &AutoVars::default());
            for path in expanded.split_whitespace() {
                let path = path.trim_matches('"');
                match std::fs::read_to_string(path) {
                    Ok(c) => {
                        let sub = parse_inner(&c, depth + 1)?;
                        merge(&mut p, sub);
                    }
                    Err(_) if silent => {}
                    Err(e) => return Err(anyhow!("line {}: include {}: {}", ln, path, e)),
                }
            }
            continue;
        }

        // Variable assignment
        if let Some((pos, op)) = find_assign(&stripped) {
            let name = stripped[..pos].trim();
            let val = stripped[pos + op.len()..].trim();
            if is_var_name(name) {
                match op {
                    "=" => p.vars.set_recursive(name, val.into()),
                    ":=" => {
                        let ex = p.vars.expand(val, &AutoVars::default());
                        p.vars.set_simple(name, ex);
                    }
                    "?=" => p.vars.set_default(name, val.into()),
                    "+=" => p.vars.append(name, val.into()),
                    _ => unreachable!(),
                }
                continue;
            }
        }

        // Rule (or target-specific var)
        let (lhs, rhs) = stripped
            .split_once(':')
            .ok_or_else(|| anyhow!("line {}: expected rule or assignment", ln))?;

        let empty_autos = AutoVars::default();
        let expand_list = |s: &str| -> Vec<String> {
            s.split_whitespace()
                .flat_map(|tok| split_tokens(&p.vars.expand(tok, &empty_autos)))
                .filter(|t| !t.is_empty())
                .collect()
        };

        let targets = expand_list(lhs);
        if targets.is_empty() {
            bail!("line {}: no targets", ln);
        }

        // Target-specific variable? If RHS has `=` and no `|` before it.
        if rhs.contains('=') && !rhs.contains('|') {
            if let Some((pos, op)) = find_assign(rhs) {
                let var_name = rhs[..pos].trim();
                let value = rhs[pos + op.len()..].trim();
                if is_var_name(var_name) {
                    let top = match op {
                        "=" | ":=" => TargetVarOp::Set(value.to_string()),
                        "+=" => TargetVarOp::Append(value.to_string()),
                        "?=" => TargetVarOp::Set(value.to_string()),
                        _ => unreachable!(),
                    };
                    for t in &targets {
                        p.target_vars
                            .entry(t.clone())
                            .or_default()
                            .push((var_name.to_string(), top.clone()));
                    }
                    continue;
                }
            }
        }

        let (normal, order) = match rhs.split_once('|') {
            Some((a, b)) => (a, Some(b)),
            None => (rhs, None),
        };
        let prereqs = expand_list(normal);
        let order_only = order.map(|s| expand_list(s)).unwrap_or_default();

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
            line: ln,
        });
        current = Some(p.rules.len() - 1);
    }

    if !conds.is_empty() {
        bail!("unterminated conditional");
    }
    Ok(p)
}

// ---------- condicionales ----------

struct CondFrame {
    active: bool,
    taken: bool,
}
fn all_active(c: &[CondFrame]) -> bool {
    c.iter().all(|f| f.active)
}

enum CondDir {
    If(bool),
    Else,
    Endif,
}

fn cond_directive(line: &str, vars: &Vars) -> Option<CondDir> {
    let ex = |s: &str| vars.expand(s.trim(), &AutoVars::default());
    if let Some(r) = line.strip_prefix("ifeq") {
        let (a, b) = cond_args(r)?;
        return Some(CondDir::If(ex(&a) == ex(&b)));
    }
    if let Some(r) = line.strip_prefix("ifneq") {
        let (a, b) = cond_args(r)?;
        return Some(CondDir::If(ex(&a) != ex(&b)));
    }
    if let Some(r) = line.strip_prefix("ifdef") {
        return Some(CondDir::If(vars.is_defined(r.trim())));
    }
    if let Some(r) = line.strip_prefix("ifndef") {
        return Some(CondDir::If(!vars.is_defined(r.trim())));
    }
    if line == "else" {
        return Some(CondDir::Else);
    }
    if line == "endif" {
        return Some(CondDir::Endif);
    }
    None
}

fn cond_args(rest: &str) -> Option<(String, String)> {
    let r = rest.trim();
    if let Some(inner) = r.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
        let (a, b) = inner.split_once(',')?;
        Some((a.trim().into(), b.trim().into()))
    } else {
        let mut it = r.splitn(2, |c: char| c.is_whitespace());
        let a = it.next()?;
        let b = it.next()?;
        Some((a.trim_matches('"').into(), b.trim_matches('"').into()))
    }
}

fn apply_cond(d: CondDir, stack: &mut Vec<CondFrame>, ln: usize) -> Result<()> {
    match d {
        CondDir::If(t) => stack.push(CondFrame {
            active: t,
            taken: t,
        }),
        CondDir::Else => {
            let f = stack
                .last_mut()
                .ok_or_else(|| anyhow!("line {}: else without if", ln))?;
            f.active = !f.taken;
            f.taken = true;
        }
        CondDir::Endif => {
            stack
                .pop()
                .ok_or_else(|| anyhow!("line {}: endif without if", ln))?;
        }
    }
    Ok(())
}

// ---------- helpers ----------

fn merge(a: &mut Parsed, b: Parsed) {
    a.rules.extend(b.rules);
    for (k, v) in b.vars.raw_map() {
        a.vars.set_recursive(k, v);
    }
    a.phony.extend(b.phony);
    a.vpath_rules.extend(b.vpath_rules);
    for (k, v) in b.target_vars {
        a.target_vars.entry(k).or_default().extend(v);
    }
    if a.first_target.is_none() {
        a.first_target = b.first_target;
    }
}

fn find_assign(line: &str) -> Option<(usize, &'static str)> {
    let b = line.as_bytes();
    for i in 0..b.len() {
        if i + 1 < b.len() && b[i] == b':' && b[i + 1] == b'=' {
            return Some((i, ":="));
        }
        if i + 1 < b.len() && b[i] == b'?' && b[i + 1] == b'=' {
            return Some((i, "?="));
        }
        if i + 1 < b.len() && b[i] == b'+' && b[i + 1] == b'=' {
            return Some((i, "+="));
        }
        if b[i] == b'=' {
            let prev = if i > 0 { b[i - 1] } else { 0 };
            if !matches!(prev, b':' | b'?' | b'+' | b'!' | b'<' | b'>') {
                return Some((i, "="));
            }
        }
    }
    None
}

fn is_var_name(s: &str) -> bool {
    !s.is_empty() && !s.chars().any(|c| c.is_whitespace() || c == ':')
}

fn strip_comment(line: &str) -> &str {
    let mut q = None;
    let b = line.as_bytes();
    for (i, &c) in b.iter().enumerate() {
        let ch = c as char;
        match q {
            Some(x) => {
                if ch == x {
                    q = None;
                }
            }
            None => {
                if ch == '"' || ch == '\'' {
                    q = Some(ch);
                } else if ch == '#' && (i == 0 || (b[i - 1] as char).is_whitespace()) {
                    return &line[..i];
                }
            }
        }
    }
    line
}

fn split_tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut q = None;
    let mut had = false;
    for ch in s.chars() {
        match q {
            Some(x) => {
                if ch == x {
                    q = None;
                } else {
                    cur.push(ch);
                }
            }
            None => {
                if ch == '"' || ch == '\'' {
                    q = Some(ch);
                    had = true;
                } else if ch.is_whitespace() {
                    if had || !cur.is_empty() {
                        out.push(std::mem::take(&mut cur));
                        had = false;
                    }
                } else {
                    cur.push(ch);
                    had = true;
                }
            }
        }
    }
    if had || !cur.is_empty() {
        out.push(cur);
    }
    out
}
