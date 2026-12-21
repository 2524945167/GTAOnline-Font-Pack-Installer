use engine::ops::{Ctx, Error, Op, Phase, Result};
use indexmap::IndexMap;
use rage::gfx::{EditText, Movie};

pub(super) struct EditTextFont;

impl Op for EditTextFont {
    const NAME: &'static str = "editTextFont";
    const SUMMARY: &'static str = "为指定文本实例重新分配字体";
    const EXAMPLE: &'static str = r#"{"update.rpf/x64/data/cdimages/scaleform_frontend.rpf/pause_menu_header.gfx":{"24":20}}"#;
    const KEYS: &'static [&'static str] = &["游戏内文件路径", "文本框的字符 ID"];
    const PHASE: Phase = Phase::EditTextFont;
    type Config = IndexMap<String, IndexMap<u16, u16>>;

    fn apply(config: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        for (path, fields) in config {
            if !cx.has_original(path)? {
                return Err(Error::Missing(path.clone()));
            }
            let mut movie = Movie::parse(&cx.read(path)?)?;
            for (&id, &font) in fields {
                EditText::set_font(&mut super::field(&mut movie, id)?.body, font)?;
            }
            cx.edit(path, movie.encode_with(false)?)?;
        }
        Ok(())
    }
}
