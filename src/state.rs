use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const STATE_PATH: &str = ".mimi/state.json";

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct State {
    #[serde(default)]
    pub targets: HashMap<String, String>,
}

impl State {
    pub fn load() -> Self {
        if let Ok(text) = std::fs::read_to_string(STATE_PATH) {
            if let Ok(loaded) = serde_json::from_str::<State>(&text) {
                return loaded;
            }
        }
        Self::default()
    }

    pub fn get(&self, target: &str) -> Option<String> {
        self.targets.get(target).cloned()
    }

    pub fn set(&mut self, target: &str, hash: String) {
        self.targets.insert(target.to_string(), hash);
    }

    pub fn save(&self) -> Result<()> {
        if let Some(parent) = std::path::Path::new(STATE_PATH).parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self)?;
        std::fs::write(STATE_PATH, text)?;
        Ok(())
    }
}
