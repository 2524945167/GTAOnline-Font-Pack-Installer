use std::{
    env,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use super::{
    Archives, Config, EntryDifference, LogicalComparator, Request, RpfComparator, RustComposer,
    clean, run_node,
};

struct Composer<'a> {
    container: &'a Path,
}

impl RustComposer for Composer<'_> {
    type Error = engine::compose::Error;

    fn compose(
        &self,
        request: &Request,
        home: &Path,
        game: &Path,
        out: &Path,
    ) -> Result<Archives, Self::Error> {
        let result = features::compose_home(
            home,
            game,
            &request.kits,
            &request.parameters,
            out,
            Some(self.container),
        )?;
        Ok(Archives {
            update: result.update,
            update2: result.update2,
            cache: result.cache,
            update2_generated: result.update2_generated,
        })
    }
}

pub struct Diff {
    pub node_elapsed: Duration,
    pub rust_elapsed: Duration,
    pub differences: Vec<EntryDifference>,
    pub update2_generated: (bool, bool),
}

pub fn run_diff(mut config: Config, mut request: Request) -> Result<Diff, String> {
    request.requested_kits_only = true;
    if env::var_os("RUST_ORACLE_TEMP_ROOT").is_none() {
        config.temp_root = PathBuf::from("D:/AI-Outputs/_tmp/rust-p2b");
    }
    let node = run_node(&config, &request).map_err(|error| error.to_string())?;
    let result = (|| {
        let composer = Composer {
            container: &config.container,
        };
        let start = Instant::now();
        let rust = composer
            .compose(
                &request,
                &node.home,
                &node.game,
                &node.directory.join("rust"),
            )
            .map_err(|error| error.to_string())?;
        let rust_elapsed = start.elapsed();
        let comparator = RpfComparator::from_config(&config).map_err(|error| error.to_string())?;
        let differences = comparator
            .compare(&node.archives, &rust)
            .map_err(|error| error.to_string())?;
        Ok(Diff {
            node_elapsed: node.elapsed,
            rust_elapsed,
            differences,
            update2_generated: (node.archives.update2_generated, rust.update2_generated),
        })
    })();
    if env::var_os("RUST_ORACLE_KEEP_DIFF").is_some() {
        eprintln!("保留对照目录 {}", node.directory.display());
    } else if let Some(id) = node.directory.file_name().and_then(|value| value.to_str()) {
        clean(&config, id).map_err(|error| error.to_string())?;
    }
    result
}
