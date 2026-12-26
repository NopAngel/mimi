use crate::executor::resolve_all;
use crate::ir::Parsed;
use anyhow::Result;
use std::collections::HashSet;

pub fn cmd_targets(parsed: &Parsed) -> Result<()> {
    println!(
        "{:<24} {:<12} {:>8} {:>8}",
        "TARGET", "KIND", "PREREQS", "RECIPES"
    );
    println!("{}", "-".repeat(56));

    let mut seen: HashSet<String> = HashSet::new();
    for rule in &parsed.rules {
        for t in &rule.targets {
            if !seen.insert(t.clone()) {
                continue;
            }
            let kind = if parsed.phony.contains(t) {
                "phony"
            } else if rule.is_pattern {
                "pattern"
            } else {
                "rule"
            };
            println!(
                "{:<24} {:<12} {:>8} {:>8}",
                t,
                kind,
                rule.prereqs.len(),
                rule.recipes.len()
            );
        }
    }

    // Also list source files (things that exist but have no rule)
    for rule in &parsed.rules {
        for p in rule.prereqs.iter().chain(rule.order_only.iter()) {
            if seen.contains(p) {
                continue;
            }
            if std::path::Path::new(p).exists() {
                seen.insert(p.clone());
                println!("{:<24} {:<12} {:>8} {:>8}", p, "source", 0, 0);
            }
        }
    }
    Ok(())
}

pub fn cmd_explain(parsed: &Parsed, targets: &[String], dot: bool) -> Result<()> {
    let resolved = resolve_all(parsed, targets)?;
    if dot {
        println!("digraph mimi {{");
        println!("  rankdir=LR;");
        for (t, r) in &resolved {
            for p in r.prereqs.iter().chain(r.order_only.iter()) {
                println!("  \"{}\" -> \"{}\";", p, t);
            }
        }
        println!("}}");
    } else {
        println!("Explain for {} target(s):\n", resolved.len());
        for (t, r) in &resolved {
            println!("• {}", t);
            if r.phony {
                println!("    phony (always runs)");
            }
            if r.recipes.is_empty() {
                println!("    source file — no recipes");
            } else {
                println!(
                    "    {} prereq(s), {} order-only, {} recipe(s)",
                    r.prereqs.len(),
                    r.order_only.len(),
                    r.recipes.len()
                );
                if !r.prereqs.is_empty() {
                    println!("    deps: {}", r.prereqs.join(", "));
                }
                for (i, recipe) in r.recipes.iter().enumerate() {
                    println!("    [{}] {}", i + 1, recipe.trim());
                }
            }
            println!();
        }
    }
    Ok(())
}
