use engine::ops::{Ctx, Op, Phase, Result};
use rage::gfx::{EditText, Movie};

use super::{CARD, Imports, field};

pub(super) struct PlayerListGta6Rank;
const COND: &[u8] = b"$Font2_cond";
const RANK: &[u8] = b"$Font2_cond_MPTimer";

impl Op for PlayerListGta6Rank {
    const NAME: &'static str = "playerListGta6Rank";
    const SUMMARY: &'static str = "开关玩家列表的新版等级图标";
    const EXAMPLE: &'static str = r#"true"#;
    const PHASE: Phase = Phase::PlayerListRank;
    type Config = bool;

    fn apply(config: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        if !config || cx.uses_custom_fonts() {
            return Ok(());
        }
        let mut movie = Movie::parse(&cx.read(CARD)?)?;
        let mut rank_id = None;
        let mut after = None;
        for (index, tag) in movie
            .tags
            .iter_mut()
            .enumerate()
            .filter(|(_, tag)| tag.code == 71)
        {
            let mut imports = Imports::parse(tag)?;
            let mut dirty = false;
            for (id, name) in &mut imports.items {
                if *id == 38 || name == b"$Font2" {
                    *name = COND.into();
                    dirty = true;
                }
                if name == COND {
                    after = Some(index + 1);
                }
                if name == RANK {
                    rank_id = Some(*id);
                }
            }
            if dirty {
                *tag = imports.tag()?;
            }
        }
        let rank_id = if let Some(id) = rank_id {
            id
        } else {
            let id = 134;
            let position = after
                .or_else(|| movie.tags.iter().position(|tag| tag.code == 1))
                .unwrap_or(movie.tags.len() - 1);
            movie.tags.insert(
                position,
                Imports::single(b"gfxfontlib.swf".to_vec(), vec![1, 0], id, RANK).tag()?,
            );
            id
        };
        let tag = field(&mut movie, 108)?;
        EditText::set_font(&mut tag.body, rank_id)?;
        tag.long = true;
        cx.edit(CARD, movie.encode_with(false)?)
    }
}
