use anyhow::Result;
use notify::{Event, EventKind, RecursiveMode, Watcher};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

pub fn watch_paths<F>(paths: Vec<PathBuf>, mut on_change: F) -> Result<()>
where
    F: FnMut(),
{
    let (tx, rx) = mpsc::channel::<()>();

    let mut watcher = notify::recommended_watcher(move |res: Result<Event, _>| {
        if let Ok(ev) = res {
            if matches!(
                ev.kind,
                EventKind::Modify(_) | EventKind::Create(_) | EventKind::Remove(_)
            ) {
                let _ = tx.send(());
            }
        }
    })?;

    let mut watched = 0;
    for p in &paths {
        if p.exists() {
            watcher.watch(p, RecursiveMode::Recursive)?;
            watched += 1;
        }
    }
    println!("[watch] watching {} path(s)    ^C to stop.", watched);

    // Initial build
    on_change();

    loop {
        if rx.recv().is_err() {
            break;
        }
        // Debounce 250ms (??)
        loop {
            match rx.recv_timeout(Duration::from_millis(250)) {
                Ok(_) => continue,
                Err(_) => break,
            }
        }
        println!("\n[watch] change detected, rebuilding...");
        on_change();
    }
    Ok(())
}
