use anyhow::{bail, Context, Result};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::process::Command;

use crate::cache::Cache;
use crate::ir::{Parsed, TargetVarOp};
use crate::state::{State, TargetState};
use crate::vars::{AutoVars, Vars};

#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub dry_run: bool,
    pub keep_going: bool,
    pub jobs: usize,
}

#[derive(Debug, Clone)]
pub struct Resolved {
    pub target: String,
    pub prereqs: Vec<String>,
    pub order_only: Vec<String>,
    pub recipes: Vec<String>,
    pub phony: bool,
    pub stem: String,
    pub siblings: Vec<String>,
}

pub fn build_all(
    parsed: &Parsed,
    targets: &[String],
    opts: &Options,
    state: &mut State,
    cache: Option<&Cache>,
) -> Result<()> {
    // Merge dynamic deps from state into a cloned parsed (they apply this run).
    let mut merged = parsed.clone();
    for (target, deps) in &state.dynamic_deps {
        for rule in &mut merged.rules {
            if rule.targets.iter().any(|t| t == target) {
                for d in deps {
                    if !rule.prereqs.contains(d) {
                        rule.prereqs.push(d.clone());
                    }
                }
            }
        }
    }

    let mut resolved: HashMap<String, Resolved> = HashMap::new();
    for t in targets {
        resolve_rec(t, &merged, &mut resolved)?;
    }
    let levels = topo_levels(&resolved)?;

    let mut new_hashes: HashMap<String, TargetState> = HashMap::new();
    for level in levels {
        let results = run_level(
            &level,
            &resolved,
            opts,
            state,
            &merged.vars,
            &merged.target_vars,
            cache,
        )?;
        new_hashes.extend(results);
    }

    // Discover dynamic deps from any `.d` files created during this run
    for (target, st) in &new_hashes {
        if let Some(deps) = find_d_file(target) {
            state.dynamic_deps.insert(target.clone(), deps);
        }
        // Early-cutoff visibility: output content hash
        let mut st2 = st.clone();
        st2.output_hash = Path::new(target)
            .exists()
            .then(|| std::fs::read(target).ok())
            .flatten()
            .map(|b| blake3::hash(&b).to_hex().to_string());
        state.set(target, st2);
    }

    Ok(())
}

pub fn resolve_all(parsed: &Parsed, targets: &[String]) -> Result<HashMap<String, Resolved>> {
    let mut resolved = HashMap::new();
    for t in targets {
        resolve_rec(t, parsed, &mut resolved)?;
    }
    Ok(resolved)
}

fn resolve_rec(target: &str, parsed: &Parsed, out: &mut HashMap<String, Resolved>) -> Result<()> {
    if out.contains_key(target) {
        return Ok(());
    }
    let r = resolve_one(target, parsed)?;
    let canonical = r.target.clone();
    out.insert(target.to_string(), r.clone());
    if canonical != target {
        out.entry(canonical).or_insert(r.clone());
    }
    for p in r.prereqs.iter().chain(r.order_only.iter()) {
        resolve_rec(p, parsed, out)?;
    }
    Ok(())
}

fn has_rule(parsed: &Parsed, name: &str) -> bool {
    parsed.rules.iter().any(|r| {
        r.targets
            .iter()
            .any(|t| t == name || (t.contains('%') && match_pct(t, name).is_some()))
    })
}

fn find_with_vpath(
    name: &str,
    vpath_dirs: &[String],
    vpath_rules: &[(String, Vec<String>)],
) -> Option<String> {
    if Path::new(name).exists() {
        return Some(name.to_string());
    }
    for (pat, dirs) in vpath_rules {
        if match_pct(pat, name).is_some() {
            for d in dirs {
                let c = Path::new(d).join(name);
                if c.exists() {
                    return Some(c.display().to_string());
                }
            }
        }
    }
    for d in vpath_dirs {
        let c = Path::new(d).join(name);
        if c.exists() {
            return Some(c.display().to_string());
        }
    }
    None
}

fn resolve_one(target: &str, parsed: &Parsed) -> Result<Resolved> {
    let empty_autos = AutoVars::default();
    let vpath_dirs: Vec<String> = parsed
        .vars
        .expand("$(VPATH)", &empty_autos)
        .split(':')
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();

    if let Some(rule) = parsed
        .rules
        .iter()
        .find(|r| !r.is_pattern && r.targets.iter().any(|t| t == target))
    {
        let canon = rule.targets[0].clone();
        let phony = rule.targets.iter().any(|t| parsed.phony.contains(t));
        return Ok(Resolved {
            target: canon,
            prereqs: rule.prereqs.clone(),
            order_only: rule.order_only.clone(),
            recipes: rule.recipes.clone(),
            phony,
            stem: String::new(),
            siblings: rule.targets.clone(),
        });
    }

    for rule in &parsed.rules {
        if !rule.is_pattern {
            continue;
        }
        for pat in &rule.targets {
            if let Some(stem) = match_pct(pat, target) {
                let resolve_dep = |p: &str| -> String {
                    let expanded = p.replace('%', &stem);
                    if !Path::new(&expanded).exists() && !has_rule(parsed, &expanded) {
                        if let Some(found) =
                            find_with_vpath(&expanded, &vpath_dirs, &parsed.vpath_rules)
                        {
                            return found;
                        }
                    }
                    expanded
                };
                let prereqs: Vec<String> = rule.prereqs.iter().map(|p| resolve_dep(p)).collect();
                let order_only: Vec<String> =
                    rule.order_only.iter().map(|p| resolve_dep(p)).collect();
                let siblings: Vec<String> =
                    rule.targets.iter().map(|t| t.replace('%', &stem)).collect();
                return Ok(Resolved {
                    target: target.to_string(),
                    prereqs,
                    order_only,
                    recipes: rule.recipes.iter().map(|r| r.replace('%', &stem)).collect(),
                    phony: parsed.phony.contains(target),
                    stem,
                    siblings,
                });
            }
        }
    }

    if Path::new(target).exists() {
        return Ok(Resolved {
            target: target.into(),
            prereqs: vec![],
            order_only: vec![],
            recipes: vec![],
            phony: false,
            stem: String::new(),
            siblings: vec![],
        });
    }

    if let Some(found) = find_with_vpath(target, &vpath_dirs, &parsed.vpath_rules) {
        return Ok(Resolved {
            target: found,
            prereqs: vec![],
            order_only: vec![],
            recipes: vec![],
            phony: false,
            stem: String::new(),
            siblings: vec![],
        });
    }

    bail!("no rule to make {:?}, and the file doesn't exist", target);
}

pub fn match_pct(pat: &str, word: &str) -> Option<String> {
    let i = pat.find('%')?;
    let (pre, suf) = (&pat[..i], &pat[i + 1..]);
    if word.len() >= pre.len() + suf.len() && word.starts_with(pre) && word.ends_with(suf) {
        Some(word[pre.len()..word.len() - suf.len()].to_string())
    } else {
        None
    }
}

pub fn topo_levels(res: &HashMap<String, Resolved>) -> Result<Vec<Vec<String>>> {
    let mut indeg: HashMap<String, usize> = HashMap::new();
    let mut dependents: HashMap<String, Vec<String>> = HashMap::new();
    for (t, r) in res {
        let mut c = 0;
        for p in r.prereqs.iter().chain(r.order_only.iter()) {
            if res.contains_key(p) {
                c += 1;
                dependents.entry(p.clone()).or_default().push(t.clone());
            }
        }
        indeg.insert(t.clone(), c);
    }
    let mut levels = Vec::new();
    let mut remaining: HashSet<String> = res.keys().cloned().collect();
    while !remaining.is_empty() {
        let level: Vec<String> = remaining
            .iter()
            .filter(|t| indeg.get(*t).copied().unwrap_or(0) == 0)
            .cloned()
            .collect();
        if level.is_empty() {
            bail!("dependency cycle detected");
        }
        for t in &level {
            remaining.remove(t);
            if let Some(ds) = dependents.get(t) {
                for d in ds {
                    *indeg.get_mut(d).unwrap() -= 1;
                }
            }
        }
        levels.push(level);
    }
    Ok(levels)
}

pub fn compute_hash_components(r: &Resolved) -> TargetState {
    let mut recipe_h = blake3::Hasher::new();
    recipe_h.update(r.target.as_bytes());
    for l in &r.recipes {
        recipe_h.update(b"\n");
        recipe_h.update(l.as_bytes());
    }
    let recipe_hash = recipe_h.finalize().to_hex().to_string();

    let mut prereq_hashes: HashMap<String, String> = HashMap::new();
    for p in &r.prereqs {
        let h = match std::fs::read(p) {
            Ok(bytes) => blake3::hash(&bytes).to_hex().to_string(),
            Err(_) => "<missing>".to_string(),
        };
        prereq_hashes.insert(p.clone(), h);
    }

    let mut overall_h = blake3::Hasher::new();
    overall_h.update(recipe_hash.as_bytes());
    let mut sorted: Vec<(&String, &String)> = prereq_hashes.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(b.0));
    for (k, v) in sorted {
        overall_h.update(b"\n");
        overall_h.update(k.as_bytes());
        overall_h.update(b"=");
        overall_h.update(v.as_bytes());
    }
    let overall = overall_h.finalize().to_hex().to_string();

    TargetState {
        overall,
        recipe_hash,
        prereq_hashes,
        output_hash: None,
    }
}

fn needs_build(r: &Resolved, prev: &State) -> bool {
    if r.phony {
        return true;
    }
    if r.recipes.is_empty() {
        return false;
    }
    if !Path::new(&r.target).exists() {
        return true;
    }
    let expected = compute_hash_components(r);
    prev.get(&r.target).map(|s| s.overall.as_str()) != Some(expected.overall.as_str())
}

fn apply_target_vars(
    target: &str,
    target_vars: &HashMap<String, Vec<(String, TargetVarOp)>>,
    base: &Vars,
) -> Vars {
    let mut merged = base.clone();
    for (key, ops) in target_vars {
        let applies = if key.contains('%') {
            match_pct(key, target).is_some()
        } else {
            key == target
        };
        if applies {
            for (name, op) in ops {
                match op {
                    TargetVarOp::Set(v) => merged.set_recursive(name, v.clone()),
                    TargetVarOp::Append(v) => merged.append(name, v.clone()),
                }
            }
        }
    }
    merged
}

fn run_level(
    level: &[String],
    resolved: &HashMap<String, Resolved>,
    opts: &Options,
    prev_state: &State,
    vars: &Vars,
    target_vars: &HashMap<String, Vec<(String, TargetVarOp)>>,
    cache: Option<&Cache>,
) -> Result<HashMap<String, TargetState>> {
    let mut out: HashMap<String, TargetState> = HashMap::new();

    if opts.jobs <= 1 || level.len() <= 1 {
        for t in level {
            let r = resolved.get(t).unwrap();
            if !needs_build(r, prev_state) {
                continue;
            }
            let st = execute_target(r, opts, vars, target_vars, cache)?;
            for sib in &r.siblings {
                out.insert(sib.clone(), st.clone());
            }
            out.insert(r.target.clone(), st);
        }
        return Ok(out);
    }

    std::thread::scope(|s| -> Result<()> {
        let handles: Vec<_> = level
            .iter()
            .map(|t| {
                let r = resolved.get(t).unwrap().clone();
                let prev = prev_state;
                let opt = *opts;
                let v = vars.clone();
                let tv = target_vars.clone();
                s.spawn(move || -> Result<Option<(Vec<String>, TargetState)>> {
                    if !needs_build(&r, prev) {
                        return Ok(None);
                    }
                    let st = execute_target(&r, &opt, &v, &tv, cache)?;
                    Ok(Some((r.siblings.clone(), st)))
                })
            })
            .collect();

        for h in handles {
            let res = h.join().map_err(|_| anyhow::anyhow!("worker panicked"))?;
            if let Some((siblings, st)) = res? {
                for s in siblings {
                    out.insert(s, st.clone());
                }
            }
        }
        Ok(())
    })?;

    Ok(out)
}

fn execute_target(
    r: &Resolved,
    opts: &Options,
    vars: &Vars,
    target_vars: &HashMap<String, Vec<(String, TargetVarOp)>>,
    cache: Option<&Cache>,
) -> Result<TargetState> {
    let expected = compute_hash_components(r);

    // Cache lookup (only for targets with a real output file, not phony)
    if !r.phony && !r.recipes.is_empty() {
        if let Some(cache) = cache {
            if let Some(bytes) = cache.get(&expected.overall) {
                if !opts.dry_run {
                    std::fs::write(&r.target, &bytes)
                        .with_context(|| format!("cache restore for {:?}", r.target))?;
                    println!("\x1b[36m[cache hit]\x1b[0m {}", r.target);
                } else {
                    println!("[cache hit] {}", r.target);
                }
                return Ok(expected);
            }
        }
    }

    // Run recipe
    if !opts.dry_run {
        run_recipes(r, opts, vars, target_vars)?;
    } else {
        run_recipes(r, opts, vars, target_vars)?;
    }

    // Store in cache
    if !r.phony && !r.recipes.is_empty() && !opts.dry_run {
        if let Some(cache) = cache {
            if let Ok(bytes) = std::fs::read(&r.target) {
                let _ = cache.put(&expected.overall, &bytes);
            }
        }
    }

    Ok(expected)
}

fn run_recipes(
    r: &Resolved,
    opts: &Options,
    vars: &Vars,
    target_vars: &HashMap<String, Vec<(String, TargetVarOp)>>,
) -> Result<()> {
    let merged = apply_target_vars(&r.target, target_vars, vars);
    let autos = AutoVars {
        target: r.target.clone(),
        first_prereq: r.prereqs.first().cloned().unwrap_or_default(),
        all_prereqs: r.prereqs.join(" "),
        stem: r.stem.clone(),
    };
    for raw in &r.recipes {
        let (silent, ignore_err, cmd_raw) = parse_prefix(raw);
        let cmd = merged.expand(&cmd_raw, &autos);
        if opts.dry_run {
            println!("{}", cmd);
            continue;
        }
        if !silent {
            println!("{}", cmd);
        }
        let status = run_shell(&cmd).with_context(|| format!("spawn recipe for {:?}", r.target))?;
        if !status.success() && !ignore_err {
            if opts.keep_going {
                eprintln!("mimi: recipe for {:?} failed; continuing (-k)", r.target);
                continue;
            }
            bail!("recipe for {:?} failed: {:?}", r.target, status.code());
        }
    }
    Ok(())
}

fn parse_prefix(raw: &str) -> (bool, bool, String) {
    let mut s = raw.trim_start().to_string();
    let (mut silent, mut ignore) = (false, false);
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

// ---------- Dynamic deps ----------

fn find_d_file(target: &str) -> Option<Vec<String>> {
    let p = Path::new(target);
    let stem = p.file_stem()?.to_str()?;

    let mut candidates: Vec<std::path::PathBuf> = vec![
        std::path::PathBuf::from(format!("{}.d", target)), // main.o.d
        std::path::PathBuf::from(format!("{}.d", stem)),   // main.d ← GCC default
    ];
    if let Some(dir) = p.parent() {
        if !dir.as_os_str().is_empty() {
            candidates.push(dir.join(format!("{}.d", stem))); // src/main.d
        }
    }

    for c in &candidates {
        if let Ok(content) = std::fs::read_to_string(c) {
            let deps = parse_d_file(&content);
            if !deps.is_empty() {
                return Some(deps);
            }
        }
    }
    None
}

fn parse_d_file(content: &str) -> Vec<String> {
    let mut out = Vec::new();
    // handle line continuations
    let joined = content.replace("\\\n", " ").replace("\\\r\n", " ");
    for line in joined.lines() {
        if let Some((_target, rhs)) = line.split_once(':') {
            for tok in rhs.split_whitespace() {
                if !tok.ends_with(':') && !tok.is_empty() {
                    out.push(tok.to_string());
                }
            }
        }
    }
    // dedup preserving order
    let mut seen = HashSet::new();
    out.into_iter().filter(|d| seen.insert(d.clone())).collect()
}
