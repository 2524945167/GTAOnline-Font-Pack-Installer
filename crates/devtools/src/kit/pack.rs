use std::path::{Path, PathBuf};

use crate::{Result, invalid};

pub fn pack(dir: &Path, out: &Path) -> Result<PathBuf> {
    install::studio::pack(dir, out).map_err(|error| invalid(error.to_string()))
}
