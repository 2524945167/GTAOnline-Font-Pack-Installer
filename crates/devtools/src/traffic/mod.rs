mod ammo;
mod appearance;
mod assets;
mod binary;
mod catalog;
mod dispatch;
mod handling;
mod names;
mod palette;
mod plates;
mod variations;
mod weapons;

use std::{fs, path::Path};

use serde_json::Value;

use crate::{Result, invalid, keys::KeySource};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Catalog,
    Appearance,
    Dispatch,
    Handling,
    Weapons,
    All,
}

pub struct Options<'a> {
    pub game: &'a Path,
    pub vanilla: &'a Path,
    pub out: &'a Path,
    pub liveries: Option<&'a Path>,
    pub mounted_from: Option<&'a Path>,
    pub dispatch_rules: Option<&'a Path>,
}

pub fn generate(command: Command, options: &Options<'_>, keys: &KeySource) -> Result<()> {
    let need_styles = matches!(command, Command::Appearance | Command::All);
    let livery_scan = if need_styles {
        Some(read_json(
            options.liveries.ok_or_else(|| invalid("缺少 --liveries"))?,
        )?)
    } else {
        None
    };
    let assets = assets::Assets::read(options, command, keys.load()?)?;
    let names = names::Names::catalog(&assets)?;
    let models = catalog::models(&assets);
    if command == Command::Handling {
        return handling::write(options.out, &assets, &names, &models);
    }
    if command == Command::Weapons {
        return weapons::write(options.out, &assets, &names, &models);
    }
    let dispatch = matches!(command, Command::Dispatch | Command::All)
        .then(|| dispatch::generate(options, &assets, &names, &models))
        .transpose()?;
    if command != Command::Dispatch {
        let stock = variations::Stock::read(&assets)?;
        let catalog = catalog::build(&assets, &names, &models, &stock)?;
        if let Some(livery_scan) = livery_scan {
            appearance::write(
                options,
                &assets,
                &names,
                &catalog.vehicles,
                &stock,
                &livery_scan,
            )?;
        }
        if matches!(command, Command::Catalog | Command::All) {
            catalog.write(options.out)?;
        }
    }
    if let Some(dispatch) = dispatch {
        write_file(options.out, "dispatch-vehicles.json", &dispatch)?;
    }
    Ok(())
}

fn read_json(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path).map_err(|e| {
        invalid(format!("{}：{e}", path.display()))
    })?)?)
}

fn write_file(root: &Path, path: &str, bytes: &[u8]) -> Result<()> {
    let dest = root.join(path);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(dest, bytes)?;
    Ok(())
}

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).unwrap_or_default()
}

fn hash(key: &str) -> u32 {
    rage::gxt2::key_hash(key)
}
