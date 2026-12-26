use crate::ir::{Parsed, Rule};
use anyhow::Result;
use serde::Deserialize;

#[derive(Deserialize)]
struct TomlFile {
    #[serde(default)]
    vars: std::collections::HashMap<String, String>,
    #[serde(default, rename = "rule")]
    rules: Vec<RuleDef>,
    #[serde(default, rename = "phony")]
    phony: Vec<RuleDef>,
}
#[derive(Deserialize)]
struct RuleDef {
    targets: Vec<String>,
    #[serde(default, alias = "deps", alias = "prereqs")]
    prereqs: Vec<String>,
    #[serde(default, alias = "recipe")]
    recipes: Vec<String>,
    #[serde(default)]
    order_only: Vec<String>,
}

pub fn parse(content: &str) -> Result<Parsed> {
    let f: TomlFile = toml::from_str(content)?;
    let mut p = Parsed::default();
    for (k, v) in f.vars {
        p.vars.set_recursive(&k, v);
    }
    let mut add = |defs: Vec<RuleDef>, is_phony: bool| {
        for d in defs {
            let is_pattern = d.targets.iter().any(|t| t.contains('%'))
                || d.prereqs.iter().any(|t| t.contains('%'));
            if is_phony {
                for t in &d.targets {
                    p.phony.insert(t.clone());
                }
            }
            if !is_phony && p.first_target.is_none() {
                p.first_target = d.targets.first().cloned();
            }
            p.rules.push(Rule {
                targets: d.targets,
                prereqs: d.prereqs,
                order_only: d.order_only,
                recipes: d.recipes,
                is_pattern,
                line: 0,
            });
        }
    };
    add(f.rules, false);
    add(f.phony, true);
    Ok(p)
}
