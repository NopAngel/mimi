use std::collections::HashMap;
use std::process::Command;

#[derive(Clone, Debug)]
enum VarValue {
    Recursive(String),
    Simple(String),
}

#[derive(Clone, Debug, Default)]
pub struct AutoVars {
    pub target: String,
    pub first_prereq: String,
    pub all_prereqs: String,
    pub stem: String,
}

#[derive(Clone, Debug, Default)]
pub struct Vars {
    map: HashMap<String, VarValue>,
}

impl Vars {
    /*
     * Important function regarding Vars
     */
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_recursive(&mut self, n: &str, v: String) {
        self.map.insert(n.into(), VarValue::Recursive(v));
    }
    pub fn set_simple(&mut self, n: &str, v: String) {
        self.map.insert(n.into(), VarValue::Simple(v));
    }
    pub fn set_default(&mut self, n: &str, v: String) {
        self.map.entry(n.into()).or_insert(VarValue::Recursive(v));
    }
    pub fn append(&mut self, n: &str, v: String) {
        self.map
            .entry(n.into())
            .and_modify(|val| {
                let s = match val {
                    VarValue::Recursive(s) | VarValue::Simple(s) => s,
                };
                if !s.is_empty() {
                    s.push(' ');
                }
                s.push_str(&v);
            })
            .or_insert(VarValue::Recursive(v));
    }
    pub fn is_defined(&self, n: &str) -> bool {
        self.map.contains_key(n)
    }

    pub fn raw_map(&self) -> impl Iterator<Item = (&str, String)> + '_ {
        self.map.iter().map(|(k, v)| {
            (
                k.as_str(),
                match v {
                    VarValue::Simple(s) | VarValue::Recursive(s) => s.clone(),
                },
            )
        })
    }

    fn get_raw(&self, n: &str) -> Option<String> {
        self.map.get(n).map(|v| match v {
            VarValue::Simple(s) | VarValue::Recursive(s) => s.clone(),
        })
    }

    pub fn expand(&self, text: &str, autos: &AutoVars) -> String {
        self.expand_at(text, autos, 0)
    }

    fn expand_at(&self, text: &str, autos: &AutoVars, depth: usize) -> String {
        let mut out = String::new();
        let mut it = text.chars().peekable();
        while let Some(ch) = it.next() {
            if ch != '$' {
                out.push(ch);
                continue;
            }
            match it.peek().copied() {
                None => out.push('$'),
                Some('$') => {
                    it.next();
                    out.push('$');
                }
                Some('(') | Some('{') => {
                    let open = it.next().unwrap();
                    let close = if open == '(' { ')' } else { '}' };
                    let mut dp = 1usize;
                    let mut inner = String::new();
                    while let Some(c) = it.next() {
                        if c == open {
                            dp += 1;
                            inner.push(c);
                        } else if c == close {
                            dp -= 1;
                            if dp == 0 {
                                break;
                            }
                            inner.push(c);
                        } else {
                            inner.push(c);
                        }
                    }
                    out.push_str(&self.resolve_expr(&inner, autos, depth));
                }
                Some('@') => {
                    it.next();
                    out.push_str(&autos.target);
                }
                Some('<') => {
                    it.next();
                    out.push_str(&autos.first_prereq);
                }
                Some('^') => {
                    it.next();
                    out.push_str(&autos.all_prereqs);
                }
                Some('*') => {
                    it.next();
                    out.push_str(&autos.stem);
                }
                Some(other) => {
                    out.push('$');
                    out.push(other);
                    it.next();
                }
            }
        }
        out
    }

    fn resolve_expr(&self, inner: &str, autos: &AutoVars, depth: usize) -> String {
        if matches!(inner, "@" | "<" | "^" | "*") {
            return match inner {
                "@" => autos.target.clone(),
                "<" => autos.first_prereq.clone(),
                "^" => autos.all_prereqs.clone(),
                "*" => autos.stem.clone(),
                _ => String::new(),
            };
        }

        // Function call (name + space)
        if let Some((fname, args_str)) = inner.split_once(char::is_whitespace) {
            if let Some(res) = call_func(fname.trim(), args_str.trim(), self, autos, depth) {
                return res;
            }
        }

        // Suffix / pattern substitution
        if let Some((var_part, sub_part)) = inner.split_once(':') {
            if let Some((old, new)) = sub_part.split_once('=') {
                let base = self.expand_at(var_part.trim(), autos, depth + 1);
                let old = self.expand_at(old.trim(), autos, depth + 1);
                let new = self.expand_at(new.trim(), autos, depth + 1);
                let out: Vec<String> = base
                    .split_whitespace()
                    .map(|w| {
                        if old.contains('%') {
                            match_pct(&old, w)
                                .map(|st| new.replace('%', &st))
                                .unwrap_or_else(|| w.into())
                        } else if let Some(stem) = w.strip_suffix(&old) {
                            format!("{}{}", stem, new)
                        } else {
                            w.to_string()
                        }
                    })
                    .collect();
                return out.join(" ");
            }
        }

        // Plain variable lookup
        if depth > 32 {
            return String::new();
        }
        match self.map.get(inner) {
            Some(VarValue::Simple(v)) => v.clone(),
            Some(VarValue::Recursive(v)) => self.expand_at(v, autos, depth + 1),
            None => String::new(),
        }
    }
}

fn split_commas(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    for (i, c) in s.char_indices() {
        match c {
            '(' | '{' => depth += 1,
            ')' | '}' => depth -= 1,
            ',' if depth == 0 => {
                out.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out
}

fn match_pct(pat: &str, word: &str) -> Option<String> {
    let i = pat.find('%')?;
    let pre = &pat[..i];
    let suf = &pat[i + 1..];
    if word.len() < pre.len() + suf.len() {
        return None;
    }
    if word.starts_with(pre) && word.ends_with(suf) {
        Some(word[pre.len()..word.len() - suf.len()].to_string())
    } else {
        None
    }
}

fn call_func(
    name: &str,
    args_str: &str,
    vars: &Vars,
    autos: &AutoVars,
    depth: usize,
) -> Option<String> {
    let args: Vec<&str> = split_commas(args_str).iter().map(|s| s.trim()).collect();
    let ex = |s: &str| vars.expand_at(s, autos, depth + 1);

    match name {
        "shell" => {
            let cmd = ex(args_str);
            let out = Command::new("sh").arg("-c").arg(&cmd).output().ok()?;
            Some(
                String::from_utf8_lossy(&out.stdout)
                    .trim_end_matches('\n')
                    .replace('\n', " "),
            )
        }
        "wildcard" => {
            let pat = ex(args_str);
            let mut hits = Vec::new();
            for p in pat.split_whitespace() {
                if let Ok(paths) = glob::glob(p) {
                    for e in paths.flatten() {
                        hits.push(e.display().to_string());
                    }
                }
            }
            Some(hits.join(" "))
        }
        "subst" if args.len() >= 3 => Some(ex(args[2]).replace(&ex(args[0]), &ex(args[1]))),
        "patsubst" if args.len() >= 3 => {
            let from = ex(args[0]);
            let to = ex(args[1]);
            let text = ex(args[2]);
            let out: Vec<String> = text
                .split_whitespace()
                .map(|w| {
                    match_pct(&from, w)
                        .map(|st| to.replace('%', &st))
                        .unwrap_or_else(|| w.into())
                })
                .collect();
            Some(out.join(" "))
        }
        "filter" | "filter-out" if args.len() >= 2 => {
            let pats: Vec<String> = ex(args[0]).split_whitespace().map(String::from).collect();
            let text = ex(args[1]);
            let invert = name == "filter-out";
            let out: Vec<String> = text
                .split_whitespace()
                .filter(|w| {
                    let m = pats.iter().any(|p| match_pct(p, w).is_some());
                    if invert {
                        !m
                    } else {
                        m
                    }
                })
                .map(String::from)
                .collect();
            Some(out.join(" "))
        }
        "dir" => Some(
            args_str
                .split_whitespace()
                .map(|w| {
                    let v = ex(w);
                    match v.rfind('/') {
                        Some(i) => v[..i + 1].to_string(),
                        None => "./".into(),
                    }
                })
                .collect::<Vec<_>>()
                .join(" "),
        ),
        "notdir" => Some(
            args_str
                .split_whitespace()
                .map(|w| {
                    let v = ex(w);
                    v.rsplit('/').next().unwrap_or("").to_string()
                })
                .collect::<Vec<_>>()
                .join(" "),
        ),
        "basename" => Some(
            args_str
                .split_whitespace()
                .map(|w| {
                    let v = ex(w);
                    v.rsplit_once('.').map(|(b, _)| b.to_string()).unwrap_or(v)
                })
                .collect::<Vec<_>>()
                .join(" "),
        ),
        "strip" => Some(
            ex(args_str)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
        ),
        "addprefix" if args.len() >= 2 => {
            let p = ex(args[0]);
            Some(
                ex(args[1])
                    .split_whitespace()
                    .map(|w| format!("{}{}", p, w))
                    .collect::<Vec<_>>()
                    .join(" "),
            )
        }
        "addsuffix" if args.len() >= 2 => {
            let s = ex(args[0]);
            Some(
                ex(args[1])
                    .split_whitespace()
                    .map(|w| format!("{}{}", w, s))
                    .collect::<Vec<_>>()
                    .join(" "),
            )
        }
        "firstword" => Some(
            ex(args_str)
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_string(),
        ),
        "lastword" => Some(
            ex(args_str)
                .split_whitespace()
                .last()
                .unwrap_or("")
                .to_string(),
        ),
        "words" => Some(ex(args_str).split_whitespace().count().to_string()),
        "call" if args.len() >= 1 => {
            // $(call NAME,a,b) — substitute $(1),(2),...
            let fname = ex(args[0]);
            let mut body = vars.get_raw(&fname)?;
            for (i, a) in args[1..].iter().enumerate() {
                let val = ex(a);
                body = body.replace(&format!("$({})", i + 1), &val);
            }
            Some(ex(&body))
        }
        _ => None,
    }
}
