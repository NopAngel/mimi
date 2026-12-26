use crate::executor::{resolve_all, topo_levels};
use crate::ir::Parsed;
use anyhow::Result;
use std::collections::HashMap;

const BOLD: &str = "\x1b[1m";
const DIM: &str = "\x1b[2m";
const CYAN: &str = "\x1b[36m";
const RESET: &str = "\x1b[0m";

/// Heuristic when no explicit `cost` is declared:
/// 1 second per recipe + 0.1 sec per character of recipe text.
fn default_cost(recipes: &[String]) -> (f32, f32) {
    let mut time = 0.0f32;
    for r in recipes {
        time += 1.0 + (r.len() as f32) * 0.005;
    }
    (time, 0.0)
}

pub fn cmd_cost(
    parsed: &Parsed,
    targets: &[String],
    budget_time: Option<f32>,
    budget_money: Option<f32>,
) -> Result<()> {
    let resolved = resolve_all(parsed, targets)?;
    let levels = topo_levels(&resolved)?;

    // Map target -> (time, money)
    let mut costs: HashMap<String, (f32, f32)> = HashMap::new();
    for (t, r) in &resolved {
        let (dt, dm) = if let Some(&(t_, m_)) = parsed.costs.get(t) {
            (t_, m_)
        } else {
            default_cost(&r.recipes)
        };
        costs.insert(t.clone(), (dt, dm));
    }

    // Critical path (longest chain)
    let mut cp: HashMap<String, f32> = HashMap::new();
    for level in &levels {
        for t in level {
            let r = resolved.get(t).unwrap();
            let own = costs.get(t).map(|(x, _)| *x).unwrap_or(0.0);
            let dep_max = r
                .prereqs
                .iter()
                .chain(r.order_only.iter())
                .filter_map(|p| cp.get(p).copied())
                .fold(0.0f32, f32::max);
            cp.insert(t.clone(), own + dep_max);
        }
    }

    let total_time: f32 = costs.values().map(|(t, _)| *t).sum();
    let total_money: f32 = costs.values().map(|(_, m)| *m).sum();
    let critical_path = cp.values().copied().fold(0.0f32, f32::max);

    println!(
        "{}mimi cost{} — {} target(s)\n",
        BOLD,
        RESET,
        resolved.len()
    );
    println!(
        "{:<24} {:>10} {:>10} {:>10}",
        "TARGET", "TIME", "MONEY", "CPATH"
    );
    println!("{}", "-".repeat(56));

    for (t, (tm, mn)) in &costs {
        let path_v = cp.get(t).copied().unwrap_or(0.0);
        println!("{:<24} {:>10.2} {:>10.2} {:>10.2}", t, tm, mn, path_v);
    }

    println!("{}", "-".repeat(56));
    println!(
        "{:<24} {:>10.2} {:>10.2} {:>10.2}",
        "TOTAL", total_time, total_money, critical_path
    );

    println!("\n{}Pareto front (time vs jobs):{}\n", CYAN, RESET);
    let max_jobs = num_cpus::get().max(1);
    let mut jobs_list: Vec<usize> = Vec::new();
    for j in [1usize, 2, 4, 8, 16, 32, max_jobs] {
        if j <= max_jobs && !jobs_list.contains(&j) {
            jobs_list.push(j);
        }
    }
    jobs_list.sort();
    for j in &jobs_list {
        let j = *j;
        let wall = critical_path.max(total_time / j as f32);
        println!(
            "  -j {:<3} → wall ≈ {:.2}s, money = {:.2}",
            j, wall, total_money
        );
    }
    if let Some(bt) = budget_time {
        if total_time > bt {
            eprintln!("\n⚠ time budget exceeded: {} > {}", total_time, bt);
            std::process::exit(2);
        }
    }
    if let Some(bm) = budget_money {
        if total_money > bm {
            eprintln!("\n⚠ money budget exceeded: {} > {}", total_money, bm);
            std::process::exit(2);
        }
    }
    Ok(())
}
