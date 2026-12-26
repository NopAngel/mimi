use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

pub struct Cache {
    dir: PathBuf,
    url: Option<String>,
    agent: ureq::Agent,
}

impl Cache {
    pub fn new(dir: Option<&Path>, url: Option<&str>) -> Result<Option<Self>> {
        let dir = match dir {
            Some(d) => {
                std::fs::create_dir_all(d)
                    .with_context(|| format!("cannot create cache dir {}", d.display()))?;
                d.to_path_buf()
            }
            None => {
                if url.is_none() {
                    return Ok(None);
                }
                PathBuf::from(".mimi/cache")
            }
        };
        std::fs::create_dir_all(&dir)?;
        Ok(Some(Self {
            dir,
            url: url.map(String::from),
            agent: ureq::AgentBuilder::new()
                .timeout(std::time::Duration::from_secs(10))
                .build(),
        }))
    }

    /// Key is the `overall` hash. Cache stores a simple file: content bytes.
    /// For multi-file outputs (rare), we only cache the primary target.
    pub fn get(&self, key: &str) -> Option<Vec<u8>> {
        let path = self.local_path(key);
        if let Ok(bytes) = std::fs::read(&path) {
            return Some(bytes);
        }
        if let Some(url) = &self.url {
            let full = format!("{}/{}/{}", url.trim_end_matches('/'), &key[..2], key);
            if let Ok(resp) = self.agent.get(&full).call() {
                let mut buf = Vec::new();
                if std::io::copy(&mut resp.into_reader(), &mut buf).is_ok() {
                    let _ = std::fs::write(&path, &buf);
                    return Some(buf);
                }
            }
        }
        None
    }

    pub fn put(&self, key: &str, bytes: &[u8]) -> Result<()> {
        let path = self.local_path(key);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, bytes)?;
        // HTTP PUT is optional; if url configured, try to push (best effort)
        if let Some(url) = &self.url {
            let full = format!("{}/{}/{}", url.trim_end_matches('/'), &key[..2], key);
            let _ = self.agent.put(&full).send_bytes(bytes);
        }
        Ok(())
    }

    fn local_path(&self, key: &str) -> PathBuf {
        let prefix = if key.len() >= 2 { &key[..2] } else { "00" };
        self.dir.join(prefix).join(key)
    }
}
