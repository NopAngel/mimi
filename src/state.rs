use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const STATE_PATH: &str = ".mimi/state.json";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TargetState {
    pub overall: String,
    #[serde(default)]
    pub recipe_hash: String,
    #[serde(default)]
    pub prereq_hashes: HashMap<String, String>,
    /// Content hash of the produced target file (for early-cutoff visibility).
    #[serde(default)]
    pub output_hash: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct State {
    #[serde(default)]
    pub targets: HashMap<String, TargetState>,
    /// Dynamic deps discovered from `.d` files after compiling.
    #[serde(default)]
    pub dynamic_deps: HashMap<String, Vec<String>>,
}

impl State {
    pub fn load() -> Self {
        if let Ok(text) = std::fs::read_to_string(STATE_PATH) {
            if let Ok(loaded) = serde_json::from_str::<State>(&text) {
                return loaded;
            }
            #[derive(Deserialize)]
            struct OldState {
                #[serde(default)]
                targets: HashMap<String, String>,
            }
            if let Ok(old) = serde_json::from_str::<OldState>(&text) {
                let mut s = State::default();
                for (k, v) in old.targets {
                    s.targets.insert(
                        k,
                        TargetState {
                            overall: v,
                            recipe_hash: String::new(),
                            prereq_hashes: HashMap::new(),
                            output_hash: None,
                        },
                    );
                }
                return s;
            }
        }
        Self::default()
    }

    pub fn get(&self, target: &str) -> Option<&TargetState> {
        self.targets.get(target)
    }

    pub fn set(&mut self, target: &str, s: TargetState) {
        self.targets.insert(target.to_string(), s);
    }

    pub fn save(&self) -> Result<()> {
        if let Some(p) = std::path::Path::new(STATE_PATH).parent() {
            std::fs::create_dir_all(p)?;
        }
        std::fs::write(STATE_PATH, serde_json::to_string_pretty(self)?)?;
        Ok(())
    }
}
