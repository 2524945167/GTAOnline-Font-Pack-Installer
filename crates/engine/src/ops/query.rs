use super::{Ctx, Result};

impl Ctx<'_, '_> {
    pub fn original_archive(&self, name: &str) -> Result<&rage::rpf::Archive> {
        self.vfs.original_archive(name)
    }

    pub fn mounted_archive(&self, path: &str) -> Result<Option<&[u8]>> {
        self.vfs.mounted_archive(path)
    }

    /// Lists directory paths defined directly in the root TOC of `root` (e.g. `dlc_patch/mpheist`).
    pub fn original_root_dirs(&self, root: &str) -> Vec<String> {
        self.vfs.original_root_dirs(root)
    }

    /// Lists all nested archive paths inside `root`, prefixed with `{root}/`.
    pub fn original_nested_archives(&self, root: &str) -> Vec<String> {
        self.vfs.original_nested_archives(root)
    }

    /// Reads the raw stored bytes of an original entry without decrypting or inflating.
    pub fn read_original_stored(&self, path: &str) -> Result<Option<Vec<u8>>> {
        self.vfs.read_original_stored(path)
    }
}
