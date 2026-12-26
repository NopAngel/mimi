mod parser;
mod vars;
mod executor;
mod state;

use anyhow::bail;
use clap::Parser;
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(name = "mimi", version, about = "A modern build system alternative to Make")]
struct Cli {
    /// Targets to build (default: first target in .mimifile)
    targets: Vec<String>,

    /// Path to the mimifile
    #[arg(short, long, default_value = ".mimifile")]
    file: PathBuf,

    /// Print commands without running them
    #[arg(short = 'n', long)]
    dry_run: bool,

    /// Parallel jobs (reserved; currently sequential)
    #[arg(short = 'j', long)]
    jobs: Option<usize>,

    /// Keep going even if a recipe fails
    #[arg(short = 'k', long)]
    keep_going: bool,
}

fn main() {
    if let Err(e) = run() {
        eprintln!("mimi: error: {:#}", e);
        std::process::exit(1);
    }
}

fn run() -> anyhow::Result<()> {
    let cli = Cli::parse();

    let content = std::fs::read_to_string(&cli.file)
        .map_err(|e| anyhow::anyhow!("cannot read {}: {}", cli.file.display(), e))?;

    let parsed = parser::parse(&content)?;

    let targets: Vec<String> = if cli.targets.is_empty() {
        match parsed.first_target.clone() {
            Some(t) => vec![t],
            None => bail!("no targets found in {}", cli.file.display()),
        }
    } else {
        cli.targets.clone()
    };

    let opts = executor::Options {
        dry_run: cli.dry_run,
        keep_going: cli.keep_going,
        jobs: cli.jobs.unwrap_or(1),
    };

    let mut state = state::State::load();
    executor::build_all(&parsed, &targets, &opts, &mut state)?;
    state.save()?;
    Ok(())
}
