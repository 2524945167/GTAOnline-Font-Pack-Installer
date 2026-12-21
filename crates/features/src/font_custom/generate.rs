use std::collections::{BTreeSet, HashMap};

use fontkit::PLATFORMS;
use indexmap::IndexMap;
use rage::gfx::{COMPACT_FONT, CompactFont, Movie, Tag};
use serde::{Deserialize, Serialize};

use super::{
    Result,
    assets::{allocator, install_fonts, replace_mapping},
    catalog::{FONTMAP, GAME_BUILD, Kind, POSITIONS, library_path},
    compose_faces::{OutlineCache, compose},
    digest, invalid,
    recipe::{Assignment, Recipe, SizeOptions, Source, assignments, validate_recipe},
    resolver::{Donors, FontCustom, Resolved, archive_reader},
};

pub struct GeneratedFile {
    pub path: String,
    pub data: Vec<u8>,
}

pub struct Generated {
    pub files: Vec<GeneratedFile>,
    pub platforms: Vec<PlatformBindings>,
}

#[derive(Serialize)]
pub struct FileReport {
    path: String,
    size: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    schema_version: u8,
    game_build: &'static str,
    files: Vec<FileReport>,
    bytes: usize,
    dependencies: Vec<&'static str>,
    platforms: Vec<PlatformPlan>,
}

#[derive(Serialize)]
struct PlatformPlan {
    #[serde(flatten)]
    bindings: PlatformBindings,
    positions: Vec<PositionReport>,
}

#[derive(Serialize)]
struct PositionReport {
    id: &'static str,
    source: Source,
    unchanged: bool,
}

#[derive(Serialize)]
pub struct PlatformBindings {
    pub lang: &'static str,
    pub bindings: Vec<BindingReport>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BindingReport {
    pub position: &'static str,
    pub alias: &'static str,
    pub source: Source,
    pub face: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_export_face: Option<String>,
    #[serde(flatten)]
    output: FaceReport,
    missing: Vec<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct FaceReport {
    id: u16,
    name: String,
    bold: u8,
    origins: IndexMap<String, usize>,
    required_count: usize,
}

#[derive(Serialize, Deserialize)]
pub struct PlanRequest {
    #[serde(default)]
    pub font_custom: Recipe,
    #[serde(flatten)]
    pub sizes: SizeOptions,
}

impl FontCustom {
    pub fn generate(&self, request: &PlanRequest) -> Result<Generated> {
        self.with_baseline(|archive, donors| {
            let read = |path: &str| archive_reader(archive, path);
            generate(donors, request, &read, &read)
        })
    }

    pub fn plan(&self, request: &PlanRequest) -> Result<Plan> {
        let generated = self.generate(request)?;
        let files: Vec<_> = generated
            .files
            .into_iter()
            .map(|f| FileReport {
                path: f.path,
                size: f.data.len(),
            })
            .collect();
        let bytes = files.iter().map(|file| file.size).sum();
        let mut by_platform: HashMap<_, _> = generated
            .platforms
            .into_iter()
            .map(|p| (p.lang, p))
            .collect();
        let platforms = PLATFORMS
            .iter()
            .map(|&lang| {
                let bindings = by_platform.remove(lang).unwrap_or(PlatformBindings {
                    lang,
                    bindings: Vec::new(),
                });
                let positions = POSITIONS
                    .iter()
                    .map(|pos| PositionReport {
                        id: pos.id,
                        source: request.font_custom.choice(pos.id).source,
                        unchanged: !bindings
                            .bindings
                            .iter()
                            .any(|binding| binding.position == pos.id),
                    })
                    .collect();
                PlatformPlan {
                    bindings,
                    positions,
                }
            })
            .collect();
        Ok(Plan {
            schema_version: 1,
            game_build: GAME_BUILD,
            files,
            bytes,
            dependencies: request.font_custom.dependencies(),
            platforms,
        })
    }
}

pub(super) fn generate(
    donors: &mut Donors,
    request: &PlanRequest,
    read: &dyn Fn(&str) -> Result<Vec<u8>>,
    current: &dyn Fn(&str) -> Result<Vec<u8>>,
) -> Result<Generated> {
    validate_recipe(&request.font_custom)?;
    request.sizes.scale()?;
    let work = assignments(&request.font_custom, request.sizes);
    let mut files = Vec::new();
    let mut platforms = Vec::new();
    if work.is_empty() {
        return Ok(Generated { files, platforms });
    }
    let mut xml = String::from_utf8_lossy(&current(FONTMAP)?).into_owned();
    for &lang in PLATFORMS {
        let (library, report) = generate_platform(donors, request.sizes, read, lang, &work)?;
        for binding in &report.bindings {
            let FaceReport { name, bold, .. } = &binding.output;
            replace_mapping(&mut xml, lang, binding.alias, name, *bold)?;
        }
        files.push(library);
        platforms.push(report);
    }
    files.push(GeneratedFile {
        path: FONTMAP.into(),
        data: xml.into_bytes(),
    });
    Ok(Generated { files, platforms })
}

fn generate_platform(
    donors: &mut Donors,
    sizes: SizeOptions,
    read: &dyn Fn(&str) -> Result<Vec<u8>>,
    lang: &'static str,
    work: &[Assignment<'_>],
) -> Result<(GeneratedFile, PlatformBindings)> {
    let path = library_path(lang);
    let base = donors.library(read, Source::Vanilla, &path)?;
    let mut movie = Movie::parse(&base.bytes)?;
    let mut allocate = allocator(&movie)?;
    let mut library = GeneratedLibrary::new(&movie)?;
    let mut aliases = IndexMap::new();
    let mut bindings = Vec::new();
    for rule in work {
        let resolved = donors.resolve(read, rule, lang)?;
        let binding = library.bind(resolved, rule, lang, sizes, &mut allocate)?;
        if aliases.insert(rule.alias, binding.output.id).is_some() {
            return Err(invalid(format!("目标字体别名重复：{}", rule.alias)));
        }
        bindings.push(binding);
    }
    let data = install_fonts(&mut movie, library.fonts, &aliases)?;
    Ok((
        GeneratedFile { path, data },
        PlatformBindings { lang, bindings },
    ))
}

struct GeneratedLibrary {
    names: BTreeSet<String>,
    outlines: OutlineCache,
    saved: HashMap<String, FaceReport>,
    fonts: Vec<Tag>,
}

impl GeneratedLibrary {
    fn new(movie: &Movie) -> Result<Self> {
        let mut names = BTreeSet::new();
        for tag in movie.tags.iter().filter(|t| t.code == COMPACT_FONT) {
            names.insert(super::face::latin1(CompactFont::parse(&tag.body)?.name()));
        }
        Ok(Self {
            names,
            outlines: OutlineCache::default(),
            saved: HashMap::new(),
            fonts: Vec::new(),
        })
    }

    fn bind(
        &mut self,
        resolved: Resolved,
        rule: &Assignment<'_>,
        lang: &str,
        sizes: SizeOptions,
        allocate: &mut impl FnMut() -> Result<u16>,
    ) -> Result<BindingReport> {
        let face = resolved.primary.name.clone();
        let source_file = resolved
            .primary
            .file
            .as_ref()
            .and_then(|file| file.rsplit(['/', '\\']).next())
            .map(str::to_owned);
        let source_export_face = resolved.source_export.clone();
        let key = serde_json::to_string(&(
            rule.choice.source,
            &rule.choice.font_id,
            &resolved.primary.name,
            &resolved.primary.file,
            &resolved.original.name,
            rule.position.kind == Kind::Timer,
        ))?;
        let output = if let Some(existing) = self.saved.get(&key) {
            existing.clone()
        } else {
            let built = self.build_face(&key, resolved, rule, lang, sizes, allocate)?;
            self.saved.insert(key, built.clone());
            built
        };
        Ok(BindingReport {
            position: rule.position.id,
            alias: rule.alias,
            source: rule.choice.source,
            face,
            source_file,
            source_export_face,
            output,
            missing: Vec::new(),
        })
    }

    fn build_face(
        &mut self,
        key: &str,
        resolved: Resolved,
        rule: &Assignment<'_>,
        lang: &str,
        sizes: SizeOptions,
        allocate: &mut impl FnMut() -> Result<u16>,
    ) -> Result<FaceReport> {
        let id = allocate()?;
        let prefix = format!("RcFont{}", digest(format!("{key}:{lang}")));
        let length = resolved.primary.name.chars().count();
        let composed = compose(resolved, rule, lang, sizes, None)?;
        let mut name =
            prefix[..prefix.len().min(if composed.same { length } else { 22 })].to_owned();
        if !self.names.insert(name.clone()) {
            name = format!("{prefix}_{id}");
            self.names.insert(name.clone());
        }
        self.fonts.push(Tag::new(
            COMPACT_FONT,
            composed.build(&name, id, &mut self.outlines)?,
        ));
        Ok(FaceReport {
            id,
            name,
            bold: u8::from(composed.metrics.flags & 2 != 0),
            origins: composed.origins,
            required_count: composed.required_count,
        })
    }
}
