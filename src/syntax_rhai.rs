/* file on the syntax of rhai */

use anyhow::{anyhow, Result};
use rhai::{Dynamic, Engine, Scope};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use crate::ir::{Parsed, Rule};

pub fn parse(content: &str) -> Result<Parsed> {
    let rules: Arc<Mutex<Vec<Rule>>> = Arc::default();
    let phony_set: Arc<Mutex<HashSet<String>>> = Arc::default();
    let vars_out: Arc<Mutex<HashMap<String, String>>> = Arc::default();

    let mut engine = Engine::new();

    // rule(targets, prereqs, recipes)
    {
        let rules = rules.clone();
        engine.register_fn(
            "rule",
            move |targets: rhai::Array, prereqs: rhai::Array, recipe: Dynamic| {
                let recipes = to_recipes(recipe);
                let targets = to_strings(targets);
                let prereqs = to_strings(prereqs);
                let is_pattern = targets.iter().any(|t| t.contains('%'))
                    || prereqs.iter().any(|t| t.contains('%'));
                rules.lock().unwrap().push(Rule {
                    targets,
                    prereqs,
                    order_only: vec![],
                    recipes,
                    is_pattern,
                    line: 0,
                });
            },
        );
    }

    // phony(name, recipes)
    {
        let rules = rules.clone();
        let phony_set = phony_set.clone();
        engine.register_fn("phony", move |name: String, recipe: Dynamic| {
            phony_set.lock().unwrap().insert(name.clone());
            let recipes = to_recipes(recipe);
            rules.lock().unwrap().push(Rule {
                targets: vec![name],
                prereqs: vec![],
                order_only: vec![],
                recipes,
                is_pattern: false,
                line: 0,
            });
        });
    }

    // var(name, value)
    {
        let vars_out = vars_out.clone();
        engine.register_fn("var", move |name: String, value: String| {
            vars_out.lock().unwrap().insert(name, value);
        });
    }

    // shell(cmd) -> string
    engine.register_fn("shell", |cmd: String| -> String {
        std::process::Command::new("sh")
            .arg("-c")
            .arg(&cmd)
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default()
    });

    // glob(pattern) -> array
    engine.register_fn("glob", |pat: String| -> rhai::Array {
        let mut out = rhai::Array::new();
        if let Ok(paths) = glob::glob(&pat) {
            for p in paths.flatten() {
                out.push(Dynamic::from(p.display().to_string()));
            }
        }
        out
    });

    // Evaluate
    let mut scope = Scope::new();
    engine
        .eval_with_scope::<Dynamic>(&mut scope, content)
        .map_err(|e| anyhow!("rhai error: {}", e))?;

    // Collect vars from scope
    let mut parsed = Parsed::default();
    for (name, _is_const, value) in scope.iter() {
        if let Some(s) = value.clone().try_cast::<String>() {
            parsed.vars.set_simple(name, s);
        }
    }
    for (k, v) in vars_out.lock().unwrap().drain() {
        parsed.vars.set_simple(&k, v);
    }

    parsed.rules = rules.lock().unwrap().drain(..).collect();
    parsed.phony = phony_set.lock().unwrap().drain().collect();

    if let Some(first) = parsed
        .rules
        .iter()
        .find(|r| !r.targets.iter().any(|t| t.starts_with('.')))
    {
        parsed.first_target = first.targets.first().cloned();
    }

    Ok(parsed)
}

fn to_strings(arr: rhai::Array) -> Vec<String> {
    arr.into_iter()
        .filter_map(|x| x.into_string().ok())
        .collect()
}

fn to_recipes(v: Dynamic) -> Vec<String> {
    if let Some(s) = v.clone().try_cast::<String>() {
        return vec![s];
    }
    if let Some(arr) = v.try_cast::<rhai::Array>() {
        return arr
            .into_iter()
            .filter_map(|x| x.into_string().ok())
            .collect();
    }
    Vec::new()
}
