/* file on the syntax of ocaml */

use crate::ir::{Parsed, Rule};
use anyhow::{anyhow, bail, Result};
use std::collections::HashMap;
use std::process::Command;

pub fn parse(content: &str) -> Result<Parsed> {
    let mut env: HashMap<String, Value> = HashMap::new();
    let mut p: Parsed = Parsed::default();

    for (ln, logical_line) in join_continuations(content) {
        let logical = logical_line.trim().to_string();
        if logical.is_empty() {
            continue;
        }

        if let Some(rest) = logical.strip_prefix("let ") {
            let (name, val) = rest
                .split_once('=')
                .ok_or_else(|| anyhow!("line {}: let needs =", ln))?;
            let name = name.trim();
            let val = val.trim();
            if let Some((fname, params_str)) = name.split_once(' ') {
                let params: Vec<String> = params_str.split_whitespace().map(String::from).collect();
                let body = parse_expr(val, ln)?;
                env.insert(
                    fname.to_string(),
                    Value::Func(Func {
                        params,
                        body,
                        env: env.clone(),
                    }),
                );
            } else {
                let v = eval(&parse_expr(val, ln)?, &mut env)?;
                env.insert(name.to_string(), v);
            }
            continue;
        }

        if let Some(rest) = logical.strip_prefix("cost ") {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            if parts.len() >= 3 {
                let tname = parts[0].trim_matches('"').to_string();
                if let (Ok(t), Ok(m)) = (parts[1].parse::<f32>(), parts[2].parse::<f32>()) {
                    p.costs.insert(tname, (t, m));
                }
            }
            continue;
        }

        if let Some(rest) = logical.strip_prefix("rule ") {
            let (targets, deps, expr_str) = parse_rule_header(rest, ln)?;
            let expr = parse_expr(expr_str, ln)?;
            let v = eval(&expr, &mut env)?;
            let recipes = value_to_recipes(&v)?;
            let is_pattern =
                targets.iter().any(|t| t.contains('%')) || deps.iter().any(|t| t.contains('%'));
            if p.first_target.is_none() {
                p.first_target = targets.first().cloned();
            }
            p.rules.push(Rule {
                targets,
                prereqs: deps,
                order_only: vec![],
                recipes,
                is_pattern,
                line: ln,
            });
            continue;
        }

        if let Some(rest) = logical.strip_prefix("phony ") {
            let (targets, _, expr_str) = parse_rule_header(rest, ln)?;
            let expr = parse_expr(expr_str, ln)?;
            let v = eval(&expr, &mut env)?;
            let recipes = value_to_recipes(&v)?;
            for t in &targets {
                p.phony.insert(t.clone());
            }
            p.rules.push(Rule {
                targets,
                prereqs: vec![],
                order_only: vec![],
                recipes,
                is_pattern: false,
                line: ln,
            });
            continue;
        }

        if let Some(rest) = logical.strip_prefix("include ") {
            let path = rest.trim().trim_matches('"');
            let c = std::fs::read_to_string(path)?;
            let sub = parse(&c)?;
            p.rules.extend(sub.rules);
            p.phony.extend(sub.phony);
            if p.first_target.is_none() {
                p.first_target = sub.first_target;
            }
            continue;
        }

        bail!("line {}: unexpected: {}", ln, logical);
    }

    for (k, v) in env {
        if let Value::Str(s) = v {
            p.vars.set_simple(&k, s);
        }
    }
    Ok(p)
}

/// Combines lines that continue the previous one (indented lines) into a single
/// logical line. Also applies `strip_comment`. Returns (initial_line, text).
fn join_continuations(content: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut acc = String::new();
    let mut start_ln = 0usize;

    for (i, raw) in content.lines().enumerate() {
        let ln = i + 1;
        let line = raw.trim_end_matches('\r');
        let stripped = strip_comment(line);
        let trimmed = stripped.trim();
        if trimmed.is_empty() {
            if !acc.is_empty() {
                out.push((start_ln, std::mem::take(&mut acc)));
            }
            continue;
        }
        let is_indented = stripped.starts_with(' ') || stripped.starts_with('\t');
        if is_indented && !acc.is_empty() {
            acc.push(' ');
            acc.push_str(trimmed);
        } else {
            if !acc.is_empty() {
                out.push((start_ln, std::mem::take(&mut acc)));
            }
            start_ln = ln;
            acc.push_str(trimmed);
        }
    }
    if !acc.is_empty() {
        out.push((start_ln, acc));
    }
    out
}

fn value_to_recipes(v: &Value) -> Result<Vec<String>> {
    match v {
        Value::Str(s) => Ok(vec![s.clone()]),
        Value::List(xs) => {
            let mut out = Vec::new();
            for x in xs {
                match x {
                    Value::Str(s) => out.push(s.clone()),
                    _ => bail!("recipe list must contain strings"),
                }
            }
            Ok(out)
        }
        _ => bail!("recipe must be a string or list of strings"),
    }
}

fn parse_rule_header(rest: &str, ln: usize) -> Result<(Vec<String>, Vec<String>, &str)> {
    let (lhs, rhs) = rest
        .split_once('=')
        .ok_or_else(|| anyhow!("line {}: rule needs =", ln))?;
    let lhs = lhs.trim();
    let (targets, rest_after_target) = parse_list_or_str(lhs, ln)?;
    let rest_after_target = rest_after_target.trim();
    let (deps, _rem) = if rest_after_target.starts_with('[') {
        parse_list_or_str(rest_after_target, ln)?
    } else {
        (vec![], rest_after_target)
    };
    Ok((targets, deps, rhs.trim()))
}

fn parse_list_or_str(s: &str, ln: usize) -> Result<(Vec<String>, &str)> {
    let s = s.trim_start();
    if s.starts_with('"') {
        let (st, rest) = parse_string(s, ln)?;
        Ok((vec![st], rest))
    } else if s.starts_with('[') {
        let mut out = Vec::new();
        let mut rest = &s[1..];
        loop {
            rest = rest.trim_start();
            if rest.starts_with(']') {
                return Ok((out, &rest[1..]));
            }
            if rest.starts_with('"') {
                let (st, r) = parse_string(rest, ln)?;
                out.push(st);
                rest = r.trim_start();
                if rest.starts_with(';') {
                    rest = &rest[1..];
                }
            } else {
                bail!("line {}: expected string in list", ln);
            }
        }
    } else {
        bail!("line {}: expected string or list", ln);
    }
}

fn parse_string(s: &str, ln: usize) -> Result<(String, &str)> {
    if !s.starts_with('"') {
        bail!("line {}: expected string", ln);
    }
    let mut out = String::new();
    let mut it = s[1..].char_indices();
    while let Some((i, c)) = it.next() {
        match c {
            '"' => return Ok((out, &s[i + 2..])),
            '\\' => {
                let (_, n) = it
                    .next()
                    .ok_or_else(|| anyhow!("line {}: bad escape", ln))?;
                out.push(match n {
                    'n' => '\n',
                    't' => '\t',
                    '\\' => '\\',
                    '"' => '"',
                    _ => n,
                });
            }
            _ => out.push(c),
        }
    }
    bail!("line {}: unterminated string", ln)
}

#[derive(Debug, Clone)]
enum Value {
    Str(String),
    List(Vec<Value>),
    Func(Func),
}
#[derive(Debug, Clone)]
struct Func {
    params: Vec<String>,
    body: Expr,
    env: HashMap<String, Value>,
}

#[derive(Debug, Clone)]
enum Expr {
    Str(String),
    Ident(String),
    Concat(Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
    List(Vec<Expr>),
    Shell(Box<Expr>),
}

fn parse_expr(s: &str, ln: usize) -> Result<Expr> {
    let mut p = P {
        s: s.trim(),
        pos: 0,
        ln,
    };
    let e = p.expr()?;
    p.skip();
    if p.pos < p.s.len() {
        bail!("line {}: trailing input: {:?}", ln, &p.s[p.pos..]);
    }
    Ok(e)
}

struct P<'a> {
    s: &'a str,
    pos: usize,
    ln: usize,
}
impl<'a> P<'a> {
    fn skip(&mut self) {
        while self.pos < self.s.len() && self.s.as_bytes()[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }
    fn peek(&self) -> Option<char> {
        self.s[self.pos..].chars().next()
    }
    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }
    fn eat(&mut self, c: char) -> bool {
        self.skip();
        if self.peek() == Some(c) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn expr(&mut self) -> Result<Expr> {
        let mut e = self.term()?;
        loop {
            self.skip();
            if self.peek() == Some('^') {
                self.bump();
                let r = self.term()?;
                e = Expr::Concat(Box::new(e), Box::new(r));
            } else {
                break;
            }
        }
        Ok(e)
    }

    fn term(&mut self) -> Result<Expr> {
        self.skip();
        match self.peek() {
            Some('"') => {
                let (st, rest) = parse_string(&self.s[self.pos..], self.ln)?;
                self.pos = self.s.len() - rest.len();
                Ok(Expr::Str(st))
            }
            Some('(') => {
                self.bump();
                let e = self.expr()?;
                self.eat(')');
                Ok(e)
            }
            Some('[') => {
                self.bump();
                let mut items = Vec::new();
                loop {
                    self.skip();
                    if self.peek() == Some(']') {
                        self.bump();
                        break;
                    }
                    items.push(self.expr()?);
                    self.skip();
                    if self.peek() == Some(';') {
                        self.bump();
                    }
                }
                Ok(Expr::List(items))
            }
            Some(c) if c.is_alphabetic() || c == '_' => {
                let start = self.pos;
                while let Some(c) = self.peek() {
                    if c.is_alphanumeric() || c == '_' {
                        self.bump();
                    } else {
                        break;
                    }
                }
                let name = &self.s[start..self.pos];
                self.skip();
                if name == "shell" {
                    let a = self.term()?;
                    return Ok(Expr::Shell(Box::new(a)));
                }
                let mut args = Vec::new();
                loop {
                    let save = self.pos;
                    self.skip();
                    match self.peek() {
                        Some('"') | Some('(') | Some('[') => args.push(self.term()?),
                        Some(c) if c.is_alphabetic() || c == '_' => args.push(self.term()?),
                        _ => {
                            self.pos = save;
                            break;
                        }
                    }
                }
                if args.is_empty() {
                    Ok(Expr::Ident(name.into()))
                } else {
                    Ok(Expr::Call(name.into(), args))
                }
            }
            x => bail!("line {}: unexpected {:?}", self.ln, x),
        }
    }
}

fn eval(e: &Expr, env: &mut HashMap<String, Value>) -> Result<Value> {
    match e {
        Expr::Str(s) => Ok(Value::Str(s.clone())),
        Expr::Ident(n) => env
            .get(n)
            .cloned()
            .ok_or_else(|| anyhow!("undefined: {}", n)),
        Expr::Concat(a, b) => {
            let (va, vb) = (eval(a, env)?, eval(b, env)?);
            match (va, vb) {
                (Value::Str(x), Value::Str(y)) => Ok(Value::Str(format!("{}{}", x, y))),
                _ => bail!("`^` needs strings"),
            }
        }
        Expr::Call(name, args) => {
            let f = env
                .get(name)
                .cloned()
                .ok_or_else(|| anyhow!("undefined: {}", name))?;
            let mut argv = Vec::new();
            for a in args {
                argv.push(eval(a, env)?);
            }
            match f {
                Value::Func(fun) => {
                    if fun.params.len() != argv.len() {
                        bail!(
                            "{} expects {} args, got {}",
                            name,
                            fun.params.len(),
                            argv.len()
                        );
                    }
                    let mut ce = fun.env.clone();
                    for (p, v) in fun.params.iter().zip(argv) {
                        ce.insert(p.clone(), v);
                    }
                    eval(&fun.body, &mut ce)
                }
                _ => bail!("{} is not a function", name),
            }
        }
        Expr::List(xs) => {
            let mut out = Vec::new();
            for x in xs {
                out.push(eval(x, env)?);
            }
            Ok(Value::List(out))
        }
        Expr::Shell(cmd_expr) => {
            let cmd = match eval(cmd_expr, env)? {
                Value::Str(s) => s,
                _ => bail!("shell needs string"),
            };
            let out = Command::new("sh").arg("-c").arg(&cmd).output()?;
            let s = String::from_utf8_lossy(&out.stdout);
            Ok(Value::Str(s.trim_end_matches('\n').replace('\n', " ")))
        }
    }
}

fn strip_comment(line: &str) -> &str {
    if let Some(i) = line.find("(*") {
        if line[i..].contains("*)") {
            return &line[..i];
        }
    }
    line
}
