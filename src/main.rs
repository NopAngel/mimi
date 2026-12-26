mod cache;
mod cost;
mod doctor;
mod executor;
mod explain;
mod ir;
mod lsp;
mod state;
mod syntax_make;
mod syntax_ocaml;
mod syntax_rhai;
mod syntax_toml;
mod variants;
mod vars;
mod watch;

use anyhow::bail;
use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};

#[derive(Parser, Debug)]
#[command(
    name = "mimi",
    version,
    about = "A modern build system alternative to Make"
)]
struct Cli {
    targets: Vec<String>,

    #[arg(short, long, default_value = ".mimifile")]
    file: PathBuf,

    #[arg(short = 'l', long = "lang")]
    lang: Option<String>,

    #[arg(short = 'n', long)]
    dry_run: bool,
    #[arg(short = 'j', long)]
    jobs: Option<String>,
    #[arg(short = 'k', long)]
    keep_going: bool,
    #[arg(short = 'w', long)]
    watch: bool,

    /// Build variant, e.g. `-V mode=release -V arch=arm64`
    #[arg(short = 'V', long = "variant", action = clap::ArgAction::Append)]
    variants: Vec<String>,

    /// Local cache directory (e.g. `.mimi/cache`)
    #[arg(long)]
    cache: Option<PathBuf>,

    /// Remote cache URL (HTTP PUT/GET)
    #[arg(long)]
    cache_url: Option<String>,

    #[command(subcommand)]
    command: Option<Cmd>,
}

#[derive(Subcommand, Debug)]
enum Cmd {
    Init {
        #[arg(default_value = ".mimifile")]
        file: PathBuf,
        #[arg(long, default_value = "ocaml")]
        lang: String,
    },
    Doctor {
        targets: Vec<String>,
        #[arg(short, long, default_value = ".mimifile")]
        file: PathBuf,
        #[arg(short = 'l', long = "lang")]
        lang: Option<String>,
    },
    Targets {
        #[arg(short, long, default_value = ".mimifile")]
        file: PathBuf,
        #[arg(short = 'l', long = "lang")]
        lang: Option<String>,
    },
    Explain {
        targets: Vec<String>,
        #[arg(short, long, default_value = ".mimifile")]
        file: PathBuf,
        #[arg(short = 'l', long = "lang")]
        lang: Option<String>,
        #[arg(long)]
        dot: bool,
    },
    Cost {
        targets: Vec<String>,
        #[arg(short, long, default_value = ".mimifile")]
        file: PathBuf,
        #[arg(short = 'l', long = "lang")]
        lang: Option<String>,
        #[arg(long)]
        budget_time: Option<f32>,
        #[arg(long)]
        budget_money: Option<f32>,
    },
    /// Start the language server (stdio)
    Lsp,
}

fn main() {
    if let Err(e) = run() {
        eprintln!("mimi: error: {:#}", e);
        std::process::exit(1);
    }
}

fn run() -> anyhow::Result<()> {
    let cli = Cli::parse();

    match &cli.command {
        Some(Cmd::Init { file, lang }) => return cmd_init(file, lang),
        Some(Cmd::Doctor {
            targets,
            file,
            lang,
        }) => {
            return cmd_doctor(file, lang.clone(), targets);
        }
        Some(Cmd::Targets { file, lang }) => {
            let parsed = load_parsed(file, lang.clone())?;
            return explain::cmd_targets(&parsed);
        }
        Some(Cmd::Explain {
            targets,
            file,
            lang,
            dot,
        }) => {
            let parsed = load_parsed(file, lang.clone())?;
            let targets: Vec<String> = if targets.is_empty() {
                parsed.first_target.clone().into_iter().collect()
            } else {
                targets.clone()
            };
            return explain::cmd_explain(&parsed, &targets, *dot);
        }
        Some(Cmd::Cost {
            targets,
            file,
            lang,
            budget_time,
            budget_money,
        }) => {
            let parsed = load_parsed(file, lang.clone())?;
            let targets: Vec<String> = if targets.is_empty() {
                parsed.first_target.clone().into_iter().collect()
            } else {
                targets.clone()
            };
            return cost::cmd_cost(&parsed, &targets, *budget_time, *budget_money);
        }
        Some(Cmd::Lsp) => return lsp::run(),
        None => {}
    }

    let jobs = parse_jobs(cli.jobs.as_deref())?;

    let mut vs = variants::Variants::default();
    for spec in &cli.variants {
        vs.add_spec(spec);
    }

    let cache_dir = cli.cache.as_deref();
    let cache_url = cli.cache_url.as_deref();
    let cache = cache::Cache::new(cache_dir, cache_url)?;

    let build_once = |targets: &[String], opts: executor::Options| -> anyhow::Result<()> {
        let mut parsed = load_parsed(&cli.file, cli.lang.clone())?;
        vs.apply(&mut parsed.vars);

        let targets: Vec<String> = if targets.is_empty() {
            parsed.first_target.clone().into_iter().collect()
        } else {
            targets.to_vec()
        };
        if targets.is_empty() {
            bail!("no targets in {}", cli.file.display());
        }

        let mut st = state::State::load();
        executor::build_all(&parsed, &targets, &opts, &mut st, cache.as_ref())?;
        st.save()?;
        Ok(())
    };

    let opts = executor::Options {
        dry_run: cli.dry_run,
        keep_going: cli.keep_going,
        jobs,
    };

    if cli.watch {
        let parsed = load_parsed(&cli.file, cli.lang.clone())?;
        let mut paths: Vec<PathBuf> = vec![cli.file.clone()];
        for rule in &parsed.rules {
            for p in rule.prereqs.iter().chain(rule.order_only.iter()) {
                let pb = PathBuf::from(p);
                if pb.exists() {
                    paths.push(pb);
                } else if let Some(parent) = pb.parent() {
                    if parent.exists() {
                        paths.push(parent.to_path_buf());
                    }
                }
            }
        }
        paths.sort();
        paths.dedup();

        let targets = cli.targets.clone();
        watch::watch_paths(paths, || {
            if let Err(e) = build_once(&targets, opts) {
                eprintln!("mimi: error: {:#}", e);
            }
        })?;
        return Ok(());
    }

    build_once(&cli.targets, opts)
}

fn load_parsed(file: &Path, lang: Option<String>) -> anyhow::Result<ir::Parsed> {
    let content = std::fs::read_to_string(file)
        .map_err(|e| anyhow::anyhow!("cannot read {}: {}", file.display(), e))?;
    let lang = lang.unwrap_or_else(|| detect_lang(file));
    match lang.as_str() {
        "ocaml" | "ml" | "mimi" => syntax_ocaml::parse(&content),
        "make" | "makefile" => syntax_make::parse(&content),
        "toml" => syntax_toml::parse(&content),
        "rhai" => syntax_rhai::parse(&content),
        other => bail!("unknown lang {:?}; use ocaml|make|toml|rhai", other),
    }
}

fn parse_jobs(s: Option<&str>) -> anyhow::Result<usize> {
    match s {
        None => Ok(1),
        Some("auto") => Ok(num_cpus::get().max(1)),
        Some(x) => x
            .parse::<usize>()
            .map_err(|_| anyhow::anyhow!("invalid --jobs value {:?}", x))
            .map(|n| n.max(1)),
    }
}

fn detect_lang(path: &Path) -> String {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if name.ends_with(".toml") {
        "toml".into()
    } else if name.ends_with(".rhai") {
        "rhai".into()
    } else if name.ends_with(".mk")
        || name == "makefile"
        || name == "gnumakefile"
        || name == "mimi.mk"
    {
        "make".into()
    } else {
        "ocaml".into()
    }
}

fn cmd_init(file: &Path, lang: &str) -> anyhow::Result<()> {
    let template = match lang {
        "ocaml" | "ml" | "mimi" => TEMPLATE_OCAML,
        "make" | "makefile" => TEMPLATE_MAKE,
        "toml" => TEMPLATE_TOML,
        "rhai" => TEMPLATE_RHAI,
        other => bail!("unknown lang {:?}", other),
    };
    if file.exists() {
        bail!("{} already exists", file.display());
    }
    std::fs::write(file, template)?;
    println!("created {}", file.display());
    Ok(())
}

fn cmd_doctor(file: &Path, lang: Option<String>, targets: &[String]) -> anyhow::Result<()> {
    let parsed = load_parsed(file, lang)?;
    let targets: Vec<String> = if targets.is_empty() {
        parsed.first_target.clone().into_iter().collect()
    } else {
        targets.to_vec()
    };
    let st = state::State::load();
    doctor::doctor(&parsed, &targets, &st)
}

const TEMPLATE_OCAML: &str = r#"let cc = "gcc"
let cflags = "-Wall -O2"
rule "%.o" ["%.c"] = cc ^ " " ^ cflags ^ " -c $< -o $@"
rule "app" ["main.o"] = cc ^ " " ^ cflags ^ " -o $@ $^"
phony "clean" = "rm -f app *.o"
"#;

const TEMPLATE_MAKE: &str = r#"CC ?= gcc
CFLAGS := -Wall -O2
app: main.o
	$(CC) $(CFLAGS) -o $@ $^
%.o: %.c
	$(CC) $(CFLAGS) -c $< -o $@
.PHONY: clean
clean:
	-rm -f app *.o
"#;

const TEMPLATE_TOML: &str = r#"[vars]
cc = "gcc"
cflags = "-Wall -O2"

[[rule]]
targets = ["main.o"]
prereqs = ["main.c"]
recipes = ["$(cc) $(cflags) -c $< -o $@"]

[[rule]]
targets = ["app"]
prereqs = ["main.o"]
recipes = ["$(cc) $(cflags) -o $@ $^"]

[[phony]]
targets = ["clean"]
recipes = ["rm -f app *.o"]
"#;

const TEMPLATE_RHAI: &str = r#"let cc = "gcc";
let cflags = "-Wall -O2";
rule(["%.o"], ["%.c"], [cc + " " + cflags + " -c $< -o $@"]);
rule(["app"], ["main.o"], [cc + " " + cflags + " -o $@ $^"]);
phony("clean", ["rm -f app *.o"]);
"#;
