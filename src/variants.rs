use crate::vars::Vars;
use std::collections::HashMap;

#[derive(Debug, Clone, Default)]
pub struct Variants {
    map: HashMap<String, String>,
}

impl Variants {
    /// Parse `"mode=release,arch=arm64"` (can be called multiple times to accumulate).
    pub fn add_spec(&mut self, spec: &str) {
        for pair in spec.split(',') {
            if let Some((k, v)) = pair.split_once('=') {
                self.map.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }

    /// Inject variant values into `Vars` as `VARIANT_<K>` and `V_<K>`.
    pub fn apply(&self, vars: &mut Vars) {
        for (k, v) in &self.map {
            let key = k.to_uppercase().replace('-', "_");
            vars.set_simple(&format!("VARIANT_{}", key), v.clone());
            vars.set_simple(&format!("V_{}", key), v.clone());
        }
    }

    /// Canonical key (sorted, so order of `--variant` flags doesn't matter).
    /// Used in cache/state keys so different variants don't collide.
    pub fn key(&self) -> String {
        let mut items: Vec<_> = self.map.iter().collect();
        items.sort();
        items
            .iter()
            .map(|(k, v)| format!("{}={}", k, v))
            .collect::<Vec<_>>()
            .join(",")
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}
