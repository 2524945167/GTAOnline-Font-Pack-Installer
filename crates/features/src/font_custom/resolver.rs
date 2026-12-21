use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    thread,
};

use engine::baseline::{
    BaselineError, FileIdentity, FontBaselineCache, GAME_BUILD, validate_font_baseline,
};
use rage::{
    crypto::NgKeys,
    gfx::{COMPACT_FONT, CompactFont, Movie},
    rpf::Archive,
};
use regex::Regex;

use super::{
    Result,
    assets::AssetTable,
    at,
    catalog::{BODY, FONTMAP, VANILLA_AUX_LIBRARIES, library_path},
    face::{Face, latin1},
    imports::{import_identity, load_import},
    invalid,
    recipe::{Assignment, Source},
};

type ReadAsset<'a> = dyn Fn(&str) -> Result<Vec<u8>> + 'a;

pub struct FontCustom {
    pub(super) backup: PathBuf,
    baseline: FontBaselineCache,
    trusted: Mutex<Option<FileIdentity>>,
    keys: Arc<NgKeys>,
    inputs: Mutex<Inputs>,
}

struct Inputs {
    donors: Donors,
    archive: Option<(FileIdentity, Archive)>,
}

impl FontCustom {
    pub fn new(backup: impl Into<PathBuf>, kits: impl Into<PathBuf>, keys: Arc<NgKeys>) -> Self {
        let backup = backup.into();
        Self {
            inputs: Mutex::new(Inputs {
                donors: Donors::new(backup.clone(), kits.into()),
                archive: None,
            }),
            backup,
            keys,
            baseline: FontBaselineCache::default(),
            trusted: Mutex::new(None),
        }
    }

    /// Accepts `update.rpf` with this identity as the verified vanilla backup without hashing it.
    /// The installer records a backup's stamp only after hashing it, so a caller whose recorded
    /// stamp still matches the file can skip the 3 GB hash; any other identity is hashed as usual.
    pub fn trust_baseline(&self, identity: FileIdentity) {
        if let Ok(mut trusted) = self.trusted.lock() {
            *trusted = Some(identity);
        }
    }

    /// Opens the vanilla archive ahead of the first preview.
    pub fn warm(&self) -> Result<()> {
        self.with_baseline(|_, _| Ok(()))
    }

    pub(super) fn with_baseline<T>(
        &self,
        read: impl FnOnce(&Archive, &mut Donors) -> Result<T>,
    ) -> Result<T> {
        let mut inputs = self.inputs.lock().map_err(|_| invalid("字体缓存已损坏"))?;
        let file = self.backup.join("update.rpf");
        let stamp = FileIdentity::from_path(&file)?
            .ok_or(BaselineError::FontBaselineMissing { build: GAME_BUILD })?;
        let Inputs { archive, donors } = &mut *inputs;
        if let Some((previous, original)) = archive
            && *previous == stamp
        {
            return read(original, donors);
        }
        let mut fresh = Donors::new(self.backup.clone(), donors.kits.clone());
        let trusted = self.trusted.lock().is_ok_and(|t| *t == Some(stamp));
        let (archive_open, result) = thread::scope(|scope| {
            // Publish a fresh archive and donor cache only after validation succeeds.
            let verified = scope.spawn(|| {
                if trusted {
                    return Ok(());
                }
                validate_font_baseline(&self.backup, Some(&self.baseline))
            });
            let generated = {
                let archive_open = Archive::open_named(&file, "update.rpf", Arc::clone(&self.keys));
                archive_open.map(|open| {
                    let result = read(&open, &mut fresh);
                    (open, result)
                })
            };
            verified
                .join()
                .map_err(|_| invalid("原版字体验证线程异常"))??;
            if FileIdentity::from_path(&file)? != Some(stamp) {
                return Err(BaselineError::FontBaselineMismatch { build: GAME_BUILD }.into());
            }
            Ok::<_, super::Error>(generated?)
        })?;
        *archive = Some((stamp, archive_open));
        *donors = fresh;
        result
    }
}

pub(super) fn archive_reader(archive: &Archive, file: &str) -> Result<Vec<u8>> {
    let rel = file.strip_prefix(r"update.rpf\").unwrap_or(file);
    Ok(archive.read(rel)?)
}

pub(super) struct Donors {
    backup: PathBuf,
    kits: PathBuf,
    libraries: HashMap<(Source, String), Arc<Library>>,
    mappings: HashMap<Source, String>,
    imports: HashMap<String, (FileIdentity, Arc<Face>)>,
}

pub(super) struct Resolved {
    pub primary: Arc<Face>,
    pub original: Arc<Face>,
    pub donor: Arc<Face>,
    pub source_export: Option<String>,
}

impl Donors {
    pub fn new(backup: PathBuf, kits: PathBuf) -> Self {
        Self {
            backup,
            kits,
            libraries: HashMap::new(),
            mappings: HashMap::new(),
            imports: HashMap::new(),
        }
    }

    pub fn resolve(
        &mut self,
        read: &ReadAsset<'_>,
        rule: &Assignment<'_>,
        lang: &str,
    ) -> Result<Resolved> {
        let donor = self.supplement(read, lang)?;
        let source = rule.choice.source;
        // For non-vanilla sources, share one fallback baseline per group on efigs and the
        // platform CJK face on CJK so aliases pointing to the same kit face deduplicate cleanly.
        let original = if source == Source::Vanilla {
            self.named(read, Source::Vanilla, lang, rule.alias)?
        } else if lang == "efigs" {
            self.named(read, Source::Vanilla, lang, rule.position.primary_alias())?
        } else {
            Arc::clone(&donor)
        };
        if source == Source::Import {
            let id = rule
                .choice
                .font_id
                .as_deref()
                .ok_or_else(|| invalid("缺少导入字体 ID"))?;
            let primary = self.imported(id)?;
            return Ok(Resolved {
                primary,
                original,
                donor,
                source_export: None,
            });
        }
        let primary = self.named(read, source, lang, rule.alias)?;
        let source_export = self
            .library(read, source, &library_path(lang))?
            .exported_name(rule.alias);
        Ok(Resolved {
            primary,
            original,
            donor,
            source_export,
        })
    }

    fn supplement(&mut self, read: &ReadAsset<'_>, lang: &str) -> Result<Arc<Face>> {
        let base = self.library(read, Source::Vanilla, &library_path(lang))?;
        let donor_name = match lang {
            "chinesesimp" => "SimpChinese",
            "chinese" => "MHeiHK-Bold",
            "japanese" => "MotoyaExGothic",
            "korean" => "HYRKorean",
            _ => "",
        };
        match base.named(donor_name, lang == "korean")? {
            Some(face) => Ok(face),
            None => self.named(read, Source::Vanilla, lang, BODY),
        }
    }

    fn imported(&mut self, id: &str) -> Result<Arc<Face>> {
        let (path, stamp) = import_identity(&self.backup, id)?;
        if let Some((previous, face)) = self.imports.get(id)
            && previous == &stamp
        {
            return Ok(Arc::clone(face));
        }
        let face = Arc::new(Face::imported(load_import(&path, id)?)?);
        if import_identity(&self.backup, id)?.1 != stamp {
            return Err(invalid("读取期间导入字体已更改"));
        }
        self.imports.insert(id.into(), (stamp, Arc::clone(&face)));
        Ok(face)
    }

    pub fn library(
        &mut self,
        read: &ReadAsset<'_>,
        source: Source,
        file: &str,
    ) -> Result<Arc<Library>> {
        let key = (source, file.to_owned());
        if let Some(library) = self.libraries.get(&key) {
            return Ok(Arc::clone(library));
        }
        let (name, bytes) = match source.kit() {
            Some(kit) => {
                let name = file.rsplit('\\').next().unwrap_or(file);
                let path = self.kits.join("base").join(kit).join("data").join(name);
                (node_path(&path), at(&path, fs::read(&path))?)
            }
            None => (file.into(), read(file)?),
        };
        let library = Arc::new(Library::parse(bytes, name)?);
        self.libraries.insert(key, Arc::clone(&library));
        Ok(library)
    }

    fn mapping(&mut self, read: &ReadAsset<'_>, source: Source) -> Result<&str> {
        if let std::collections::hash_map::Entry::Vacant(slot) = self.mappings.entry(source) {
            let bytes = match source.kit() {
                Some(kit) => {
                    let path = self.kits.join("base").join(kit).join("data/fontmap.xml");
                    at(&path, fs::read(&path))?
                }
                None => read(FONTMAP)?,
            };
            slot.insert(String::from_utf8_lossy(&bytes).into_owned());
        }
        Ok(&self.mappings[&source])
    }

    fn named(
        &mut self,
        read: &ReadAsset<'_>,
        source: Source,
        lang: &str,
        alias: &str,
    ) -> Result<Arc<Face>> {
        let xml = self.mapping(read, source)?;
        let re = Regex::new(&format!(
            r#"<{}\s+name="{}"\s+mapping="([^"]+)"\s+bold="([01])"\s*/>"#,
            regex::escape(lang),
            regex::escape(alias)
        ))
        .map_err(|_| invalid("字体映射表达式无效"))?;
        let mut matches = re.captures_iter(xml);
        let entry = matches
            .next()
            .filter(|_| matches.next().is_none())
            .ok_or_else(|| invalid(format!("字体映射应唯一：{lang}/{alias}")))?;
        let name = entry[1].to_owned();
        let bold = &entry[2] == "1";
        let primary_lib = library_path(lang);
        let extras: &[&str] = if source == Source::Vanilla {
            VANILLA_AUX_LIBRARIES
        } else {
            &VANILLA_AUX_LIBRARIES[..2]
        };
        for file in std::iter::once(primary_lib.as_str()).chain(extras.iter().copied()) {
            if let Some(face) = self.library(read, source, file)?.named(&name, bold)? {
                return Ok(face);
            }
        }
        Err(invalid(format!(
            "找不到字体映射：{source:?}/{lang}/{alias}：{name}"
        )))
    }
}

fn node_path(path: &Path) -> String {
    let value = path.display().to_string();
    if cfg!(windows) {
        value.replace('/', "\\")
    } else {
        value
    }
}

struct LibraryFace {
    id: u16,
    name: String,
    bold: bool,
    body: Arc<[u8]>,
    decoded: OnceLock<Arc<Face>>,
}

pub(super) struct Library {
    pub bytes: Vec<u8>,
    file: String,
    faces: Vec<LibraryFace>,
    exports: Vec<(u16, Vec<u8>)>,
}

impl Library {
    fn parse(bytes: Vec<u8>, file: String) -> Result<Self> {
        let movie = Movie::parse(&bytes)?;
        let mut faces = Vec::new();
        let mut exports = Vec::new();
        for tag in movie.tags {
            if tag.code == COMPACT_FONT {
                let blanked = CompactFont::parse(&tag.body)?.blank_spacer();
                let body: Arc<[u8]> = blanked.unwrap_or(tag.body).into();
                let font = CompactFont::parse(&body)?;
                faces.push(LibraryFace {
                    id: font.id(),
                    name: latin1(font.name()),
                    bold: font.metrics().flags & 2 != 0,
                    body,
                    decoded: OnceLock::new(),
                });
            } else if tag.code == 56 {
                exports.extend(AssetTable::parse(&tag)?.items);
            }
        }
        Ok(Self {
            bytes,
            file,
            faces,
            exports,
        })
    }

    fn named(&self, name: &str, bold: bool) -> Result<Option<Arc<Face>>> {
        // Prefer exact bold match, falling back to name-only because kit fontmaps
        // tag aliases like $Bauhaus/$Machine/$Lubalin as bold="1" over regular faces.
        let Some(item) = self
            .faces
            .iter()
            .find(|item| item.name == name && item.bold == bold)
            .or_else(|| self.faces.iter().find(|item| item.name == name))
        else {
            return Ok(None);
        };
        if let Some(face) = item.decoded.get() {
            return Ok(Some(Arc::clone(face)));
        }
        let face = Arc::new(Face::compact(Arc::clone(&item.body), self.file.clone())?);
        Ok(Some(Arc::clone(item.decoded.get_or_init(|| face))))
    }

    fn exported_name(&self, alias: &str) -> Option<String> {
        let (id, _) = self
            .exports
            .iter()
            .find(|(_, name)| name == alias.as_bytes())?;
        self.faces
            .iter()
            .find(|face| face.id == *id)
            .map(|face| face.name.clone())
    }
}
