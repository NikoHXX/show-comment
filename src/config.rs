//! Persistent Show Comment options (storage-backed; no host settings UI yet).

use openidea_plugin::host::storage;
use openidea_plugin::Error;

const TREE_KEY: &str = "tree-enabled";
const LINE_KEY: &str = "line-end-enabled";
const PREFIX_KEY: &str = "line-end-prefix";
const MAX_KEY: &str = "summary-max";

#[derive(Clone, Debug)]
pub struct Config {
    pub tree_enabled: bool,
    pub line_end_enabled: bool,
    pub prefix: String,
    pub summary_max: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            tree_enabled: true,
            line_end_enabled: true,
            prefix: " // ".into(),
            summary_max: 80,
        }
    }
}

impl Config {
    pub fn load() -> Self {
        let mut c = Self::default();
        if let Ok(Some(v)) = storage::get(TREE_KEY) {
            c.tree_enabled = v != "0" && v != "false";
        }
        if let Ok(Some(v)) = storage::get(LINE_KEY) {
            c.line_end_enabled = v != "0" && v != "false";
        }
        if let Ok(Some(v)) = storage::get(PREFIX_KEY) {
            if !v.is_empty() {
                c.prefix = v;
            }
        }
        if let Ok(Some(v)) = storage::get(MAX_KEY) {
            if let Ok(n) = v.parse::<usize>() {
                c.summary_max = n.clamp(20, 200);
            }
        }
        c
    }

    pub fn save(&self) -> Result<(), Error> {
        storage::set(TREE_KEY, if self.tree_enabled { "1" } else { "0" })?;
        storage::set(LINE_KEY, if self.line_end_enabled { "1" } else { "0" })?;
        storage::set(PREFIX_KEY, &self.prefix)?;
        storage::set(MAX_KEY, &self.summary_max.to_string())?;
        Ok(())
    }

    pub fn either_on(&self) -> bool {
        self.tree_enabled || self.line_end_enabled
    }
}
