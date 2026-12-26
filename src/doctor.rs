use anyhow::Result;
use std::path::Path;

use crate::executor::{compute_hash_components, resolve_all, topo_levels, Resolved};
use crate::ir::Parsed;
use crate::state::State;

const GREEN: &str = "\x1b[32m";
const YELLOW: &str = "\x1b[33m";
const RED: &str = "\x1b[31m";
const CYAN: &str = "\x1b[36m";
const DIM: &str = "\x1b[2m";
const BOLD: &str = "\x1b[1m";
const RESET: &str = "\x1b[0m";

pub fn doctor(parsed: &Parsed, targets: &[String], state: &State) -> Result<()> {
    let resolved = resolve_all(parsed, targets)?;
    let levels = topo_levels(&resolved)?;
    let ordered: Vec<String> = levels.into_iter().flatten().collect();

    println!(
        "{}mimi doctor{} — {} target(s)\n",
        BOLD,
        RESET,
        ordered.len()
    );

    for target in &ordered {
        let r = resolved.get(target).unwrap();
        print_target_status(r, state);
    }
    Ok(())
}

fn print_target_status(r: &Resolved, state: &State) {
    if r.phony {
        println!(
            "  {}{}{} {}phony{} — always runs",
            CYAN, r.target, RESET, DIM, RESET
        );
        return;
    }
    if r.recipes.is_empty() {
        println!(
            "  {}{}{} {}source file — no recipes{}",
            DIM, r.target, RESET, DIM, RESET
        );
        return;
    }
    if !Path::new(&r.target).exists() {
        println!(
            "  {}{}{} {}{} MISSING{} — will build",
            BOLD, r.target, RESET, RED, "→", RESET
        );
        return;
    }

    let expected = compute_hash_components(r);
    let stored = state.get(&r.target);

    match stored {
        None => {
            println!(
                "  {}{}{} {}{} NEW{} — never built",
                BOLD, r.target, RESET, CYAN, "→", RESET
            );
        }
        Some(prev) => {
            if prev.overall == expected.overall {
                println!(
                    "  {}{}{} {}{} up-to-date{}",
                    BOLD, r.target, RESET, GREEN, "→", RESET
                );
                return;
            }
            println!(
                "  {}{}{} {}{} REBUILD{}",
                BOLD, r.target, RESET, YELLOW, "→", RESET
            );

            if prev.recipe_hash != expected.recipe_hash {
                println!("      {}recipe changed{}", YELLOW, RESET);
                if !prev.recipe_hash.is_empty() {
                    println!(
                        "        {}old: {}…{}",
                        DIM,
                        &prev.recipe_hash[..prev.recipe_hash.len().min(12)],
                        RESET
                    );
                }
                println!(
                    "        {}new: {}…{}",
                    DIM,
                    &expected.recipe_hash[..expected.recipe_hash.len().min(12)],
                    RESET
                );
            }

            for (k, v) in &expected.prereq_hashes {
                match prev.prereq_hashes.get(k) {
                    Some(old) if old == v => {}
                    Some(_) => println!("      {}prereq {} changed{}", YELLOW, k, RESET),
                    None => println!("      {}prereq {} is new{}", CYAN, k, RESET),
                }
            }
            for k in prev.prereq_hashes.keys() {
                if !expected.prereq_hashes.contains_key(k) {
                    println!("      {}prereq {} removed{}", DIM, k, RESET);
                }
            }
        }
    }
}
