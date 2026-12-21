/// Allowed kit config operation keys (Node `f0` minus removed `yscPatch`).
pub const ALLOWED_OPS: &[&str] = &[
    "popVehicles",
    "carStyles",
    "replaceFiles",
    "webText",
    "hudPatch",
    "subtitleFonts",
    "subtitleFontsOverride",
    "gxt2Set",
    "editTextFont",
    "trees",
    "files",
    "tcSet",
    "tcNight",
    "tcVanilla",
    "tcModSet",
    "tcModVanilla",
    "mounts",
    "rpfReplace",
    "psoFloats",
    "psoMul",
    "textAll",
    "pickups",
    "weapons",
    "handling",
    "xmlValues",
    "xmlAll",
    "xmlScale",
    "poolSizes",
    "hudColors",
    "playerListColour",
    "playerListGta6Rank",
    "texTint",
    "landingMenu",
    "tcRow",
    "cloudDensity",
    "weathers",
    "tcMul",
    "tcCopy",
    "tcColumns",
    "xmlAttr",
    "lightStyle",
    "tcModStrip",
    "tcModWarm",
    "tcModClear",
    "tcModAdd",
    "tcModFrom",
    "tcTint",
    "rootFiles",
    "rootTrees",
    "texClear",
];

pub(super) const fn name_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

#[derive(serde::Serialize)]
pub struct CatalogEntry {
    pub name: &'static str,
    pub phase: String,
    pub summary: &'static str,
    pub schema: schemars::Schema,
    pub generator: bool,
}

impl super::Registry {
    pub fn catalog(self) -> Vec<CatalogEntry> {
        let mut seen = std::collections::BTreeSet::new();
        self.handlers()
            .filter(|handler| seen.insert(handler.name))
            .map(|handler| CatalogEntry {
                name: handler.name,
                phase: self
                    .handlers()
                    .filter(|other| other.name == handler.name)
                    .map(|other| format!("{:?}", other.phase))
                    .collect::<Vec<_>>()
                    .join(", "),
                summary: handler.summary,
                schema: (handler.schema)(),
                generator: false,
            })
            .collect()
    }

    pub fn config_problems(
        self,
        config: &serde_json::Map<String, serde_json::Value>,
    ) -> Vec<String> {
        config
            .iter()
            .flat_map(|(name, value)| {
                self.handlers()
                    .filter(move |handler| handler.name == name)
                    .filter_map(move |handler| {
                        (handler.prepare)(value.clone())
                            .err()
                            .map(|e| e.to_string())
                    })
            })
            .collect()
    }
}

impl super::Handler {
    pub const fn of<O: super::Op>() -> Self
    where
        O::Config: schemars::JsonSchema,
    {
        Self {
            name: O::NAME,
            phase: O::PHASE,
            summary: O::SUMMARY,
            schema: || {
                let mut schema = schemars::schema_for!(O::Config);
                schema.insert("description".into(), serde_json::Value::from(O::SUMMARY));
                if !O::KEYS.is_empty() {
                    schema.insert("x-keys".into(), serde_json::Value::from(O::KEYS.to_vec()));
                }
                if let Ok(example) = serde_json::from_str::<serde_json::Value>(O::EXAMPLE) {
                    schema.insert("examples".into(), serde_json::Value::Array(vec![example]));
                }
                schema
            },
            prepare: |value| {
                let cfg = serde_json::from_value::<O::Config>(value).map_err(|source| {
                    super::Error::Config {
                        name: O::NAME.into(),
                        source,
                    }
                })?;
                Ok(Box::new(move |cx| O::apply(&cfg, cx)))
            },
        }
    }
}
