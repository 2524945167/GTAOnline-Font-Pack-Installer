//! Read-only lookups the window makes: style glyphs, vehicle lists, the custom-font catalog.

use engine::kit::ParamType;
use serde_json::{Map, Value};

use super::{Backend, Reply, raw};

impl Backend {
    pub fn glyphs(&self, body: &Value) -> Reply {
        let kits = self.kits()?;
        let mut glyphs = self
            .glyphs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        raw(&glyphs.glyphs(&kits, body).map_err(|e| e.to_string())?)
    }

    pub fn vehicles(&self) -> Reply {
        let kits = self.kits()?;
        let game_dir = self.lock().game_dir.clone();
        raw(
            &features::traffic::vehicle_catalog(&kits, game_dir.as_deref())
                .map_err(|e| e.to_string())?,
        )
    }

    pub fn vehicle_appearance(&self) -> Reply {
        let kits = self.kits()?;
        raw(&features::traffic::vehicle_appearance(&kits).map_err(|e| e.to_string())?)
    }

    /// What the kit lets the user edit and its stock numbers, with the fields this version knows.
    pub fn stat_catalog(&self, kind: ParamType) -> Reply {
        let kits = self.kits()?;
        let path = kits
            .iter()
            .find_map(|kit| {
                let param = kit.params.iter().find(|p| p.param_type == kind)?;
                Some(kit.dir.join(param.catalog.as_deref()?))
            })
            .ok_or("没有对应的组件")?;
        let content =
            std::fs::read_to_string(&path).map_err(|e| format!("{}：{e}", path.display()))?;
        let mut catalog: Map<String, Value> =
            serde_json::from_str(&content).map_err(|e| e.to_string())?;
        let (table, _) = kind.stat_fields().ok_or("没有对应的参数表")?;
        let fields: Map<String, Value> = serde_json::from_str(table).map_err(|e| e.to_string())?;
        catalog.extend(fields);
        raw(&catalog)
    }

    pub fn font_custom_catalog(&self) -> Reply {
        raw(&features::font_custom::catalog(
            &self.backup_dir(),
            &self.kits_dir(),
        ))
    }
}
