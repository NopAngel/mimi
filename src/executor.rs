use anyhow::{bail, Context, Result};
use std::collections::HashSet;
use std::path::Path;
use std::process::Command;

use crate::parser::Parsed;
use crate::state::State;
use crate::vars::AutoVars;

#[derive(Debug, Clone)]
pub struct Options {
    pub dry_run: bool,
    pub keep_going: bool,
    pub jobs: usize,
}

#[derive(Debug, Clone)]
struct Resolved {
    target: String,
    prereqs: Vec<String>,
    order_only: Vec<String>,
    recipes: Vec<String>,
    phony: bool,
    stem: String,
    siblings: Vec<String>,
}

pub fn build_all(
    parsed: &Parsed,
    targets: &[String],
    opts: &Options,
    state: &mut State,
) -> Result<()> {
    let mut ctx = Ctx {
        parsed,
        opts,
        state,
        visiting: HashSet::new(),
        built: HashSet::new(),
    };
    for t in targets {
        ctx.build(t)?;
    }
    Ok(())
}

struct Ctx<'a> {
    parsed: &'a Parsed,
    opts: &'a Options,
    state: &'a mut State,
    visiting: HashSet<String>,
    built: HashSet<String>,
}

impl<'a> Ctx<'a> {
    fn build(&mut self, target: &str) -> Result<()> {
        if self.built.contains(target) {
            return Ok(());
        }
        if self.visiting.contains(target) {
            bail!("dependency cycle detected involving {:?}", target);
        }

        self.visiting.insert(target.to_string());

        let resolved = self.resolve(target)?;

        for pre in &resolved.prereqs {
            self.build(pre)?;
        }
        for pre in &resolved.order_only {
            self.build(pre)?;
        }

        if self.needs_build(&resolved)? {
            self.run_recipes(&resolved)?;
            let h = self.compute_hash(&resolved);
            for sib in &resolved.siblings {
                self.built.insert(sib.clone());
                self.state.set(sib, h.clone());
            }
            self.built.insert(resolved.target.clone());
            self.state.set(&resolved.target, h);
        }

        self.visiting.remove(target);
        self.built.insert(target.to_string());
        Ok(())
    }

    fn resolve(&self, target: &str) -> Result<Resolved> {
        // Exact rule?
        if let Some(rule) = self
            .parsed
            .rules
            .iter()
            .find(|r| !r.is_pattern && r.targets.iter().any(|t| t == target))
        {
            let phony = rule.targets.iter().any(|t| self.parsed.phony.contains(t));
            return Ok(Resolved {
                target: target.to_string(),
                prereqs: rule.prereqs.clone(),
                order_only: rule.order_only.clone(),
                recipes: rule.recipes.clone(),
                phony,
                stem: String::new(),
                siblings: rule.targets.clone(),
            });
        }

        // Pattern rule?
        for rule in &self.parsed.rules {
            if !rule.is_pattern {
                continue;
            }
            for pat in &rule.targets {
                if let Some(stem) = match_pattern(pat, target) {
                    let prereqs = rule
                        .prereqs
                        .iter()
                        .map(|p| substitute_stem(p, &stem))
                        .collect();
                    let order_only = rule
                        .order_only
                        .iter()
                        .map(|p| substitute_stem(p, &stem))
                        .collect();
                    let recipes = rule
                        .recipes
                        .iter()
                        .map(|r| r.replace('%', &stem))
                        .collect();
                    let siblings = rule
                        .targets
                        .iter()
                        .map(|t| substitute_stem(t, &stem))
                        .collect();
                    return Ok(Resolved {
                        target: target.to_string(),
                        prereqs,
                        order_only,
                        recipes,
                        phony: self.parsed.phony.contains(target),
                        stem,
                        siblings,
                    });
                }
            }
        }

        // No rule: source file if it exists.
        if Path::new(target).exists() {
            return Ok(Resolved {
                target: target.to_string(),
                prereqs: Vec::new(),
                order_only: Vec::new(),
                recipes: Vec::new(),
                phony: false,
                stem: String::new(),
                siblings: Vec::new(),
            });
        }

        bail!(
            "no rule to make target {:?}, and the file does not exist",
            target
        )
    }

    fn needs_build(&self, r: &Resolved) -> Result<bool> {
        if r.phony {
            return Ok(true);
        }
        if r.recipes.is_empty() {
            return Ok(false);
        }
        if !Path::new(&r.target).exists() {
            return Ok(true);
        }
        let expected = self.compute_hash(r);
        let stored = self.state.get(&r.target);
        Ok(stored.as_deref() != Some(expected.as_str()))
    }

    fn compute_hash(&self, r: &Resolved) -> String {
        let mut h = blake3::Hasher::new();
        h.update(b"target:");
        h.update(r.target.as_bytes());
        h.update(b"\nrecipe:");
        for line in &r.recipes {
            h.update(b"\n");
            h.update(line.as_bytes());
        }
        h.update(b"\nprereqs:");
        for p in &r.prereqs {
            h.update(b"\n");
            h.update(p.as_bytes());
            h.update(b":");
            if let Ok(bytes) = std::fs::read(p) {
                let digest = blake3::hash(&bytes);
                h.update(digest.as_bytes());
            } else {
                h.update(b"<missing>");
            }
        }
        h.finalize().to_hex().to_string()
    }

    fn run_recipes(&mut self, r: &Resolved) -> Result<()> {
        let autos = AutoVars {
            target: r.target.clone(),
            first_prereq: r.prereqs.first().cloned().unwrap_or_default(),
            all_prereqs: r.prereqs.join(" "),
            stem: r.stem.clone(),
        };

        for raw in &r.recipes {
            let (silent, ignore_error, cmd) = parse_recipe_prefix(raw);
            let cmd = self.parsed.vars.expand(&cmd, &autos);

            if self.opts.dry_run {
                println!("{}", cmd);
                continue;
            }
            if !silent {
                println!("{}", cmd);
            }
            let status = run_shell(&cmd)
                .with_context(|| format!("failed to spawn recipe for {:?}", r.target))?;
            if !status.success() && !ignore_error {
                if self.opts.keep_going {
                    eprintln!("mimi: recipe for {:?} failed; continuing (-k)", r.target);
                    return Ok(());
                }
                bail!(
                    "recipe for {:?} failed with status {:?}",
                    r.target,
                    status.code()
                );
            }
        }
        Ok(())
    }
}

fn parse_recipe_prefix(raw: &str) -> (bool, bool, String) {
    let mut s = raw.trim_start().to_string();
    let mut silent = false;
    let mut ignore = false;
    loop {
        if s.starts_with('@') {
            silent = true;
            s.remove(0);
        } else if s.starts_with('-') {
            ignore = true;
            s.remove(0);
        } else if s.starts_with('+') {
            s.remove(0);
        } else {
            break;
        }
    }
    (silent, ignore, s.trim_start().to_string())
}

fn run_shell(cmd: &str) -> std::io::Result<std::process::ExitStatus> {
    #[cfg(unix)]
    {
        Command::new("sh").arg("-c").arg(cmd).status()
    }
    #[cfg(windows)]
    {
        Command::new("cmd").arg("/C").arg(cmd).status()
    }
}

fn match_pattern(pattern: &str, target: &str) -> Option<String> {
    let idx = pattern.find('%')?;
    let prefix = &pattern[..idx];
    let suffix = &pattern[idx + 1..];
    if target.len() < prefix.len() + suffix.len() {
        return None;
    }
    if target.starts_with(prefix) && target.ends_with(suffix) {
        Some(target[prefix.len()..target.len() - suffix.len()].to_string())
    } else {
        None
    }
}

fn substitute_stem(s: &str, stem: &str) -> String {
    s.replace('%', stem)
}
