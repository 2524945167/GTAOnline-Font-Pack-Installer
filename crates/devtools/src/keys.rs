use std::{path::PathBuf, sync::Arc};

use rage::crypto::NgKeys;

use crate::Result;

#[derive(Default)]
pub struct KeySource {
    pub directory: Option<PathBuf>,
    pub container: Option<PathBuf>,
}

impl KeySource {
    pub fn load(&self) -> Result<Arc<NgKeys>> {
        let keys = if let Some(dir) = &self.directory {
            NgKeys::from_directory(dir)
        } else if let Some(exe) = &self.container {
            NgKeys::from_container(exe)
        } else {
            NgKeys::from_environment()
        };
        Ok(Arc::new(keys?))
    }
}
