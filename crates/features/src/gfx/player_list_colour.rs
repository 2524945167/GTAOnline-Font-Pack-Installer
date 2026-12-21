use engine::ops::{Ctx, Error, Op, Phase, Result};
use rage::{
    avm1::{self, Action, Edit},
    gfx::{Movie, Tag},
};

use super::{CARD, exactly_one, first_pool, pool_index, swapped_f64};

#[derive(serde::Deserialize, schemars::JsonSchema)]
#[serde(transparent)]
#[schemars(extend("x-color" = "rgb"))]
pub(super) struct Rgb(Vec<u8>);

pub(super) struct PlayerListColour;

impl Op for PlayerListColour {
    const NAME: &'static str = "playerListColour";
    const SUMMARY: &'static str = "设置玩家列表颜色";
    const EXAMPLE: &'static str = r#"[142,78,198]"#;
    const PHASE: Phase = Phase::PlayerListColour;
    type Config = Rgb;

    fn apply(channels: &Self::Config, cx: &mut Ctx<'_, '_>) -> Result<()> {
        let [red, green, blue, ..] = channels.0.as_slice() else {
            return Err(Error::Invalid("playerListColour: 需要 RGB 颜色".into()));
        };
        let mut movie = Movie::parse(&cx.read(CARD)?)?;
        let mut matches = Vec::new();
        for (i, tag) in movie.tags.iter().enumerate() {
            let pool = first_pool(tag)?;
            if pool.contains(&b"hBGColourEnum".as_slice())
                && pool.contains(&b"ApplyHudColour".as_slice())
            {
                matches.push(i);
            }
        }
        let target = &mut movie.tags[exactly_one(matches.into_iter(), "playerListColour 类")?];
        patch(target, [100, *blue, *green, *red])?;
        cx.edit(CARD, movie.encode_with(false)?)
    }
}

fn patch(tag: &mut Tag, parameters: [u8; 4]) -> Result<()> {
    let mut pool = first_pool(tag)?;
    let original = &tag.body[2..];
    let actions = avm1::actions(original)?;
    let mut code = original.to_vec();
    let mut edits = Vec::new();
    let index = |name: &[u8]| pool.iter().position(|&key| key == name).map(|v| v as u16);
    let (colour_enum, apply, com) = (
        index(b"hBGColourEnum"),
        index(b"ApplyHudColour"),
        index(b"com"),
    );
    let members = [index(b"taggedMC"), index(b"highlightBGMC")];
    let selected = add_colourise(&mut pool, &actions, &mut edits)?;
    let args: Vec<_> = parameters
        .into_iter()
        .flat_map(|n| [7, n, 0, 0, 0])
        .collect();
    let args = avm1::encode_action(avm1::PUSH, &args)?;
    let mut count = 0;
    for i in 0..actions.len().saturating_sub(4) {
        let expr = &actions[i..actions.len().min(i + 18)];
        if let Some((offset, size, method)) =
            find_colour_call(expr, colour_enum, members, com, apply)?
        {
            if size == 4 {
                code[offset..offset + 4].copy_from_slice(&5_i32.to_le_bytes());
            } else {
                code[offset..offset + 8].copy_from_slice(&swapped_f64(5.0));
            }
            code[method] = selected;
            edits.push(Edit {
                offset: expr[0].offset,
                delete: expr[1].end - expr[0].offset,
                insert: args.clone(),
            });
            count += 1;
        }
    }
    if count != 3 {
        return Err(Error::Invalid(format!(
            "playerListColour: 找到 {count} 处颜色调用，预期 3 处"
        )));
    }
    let code = avm1::relocate(&code, &edits)?;
    tag.body.truncate(2);
    tag.body.extend(code);
    tag.long = true;
    Ok(())
}

fn add_colourise(
    pool: &mut Vec<&[u8]>,
    actions: &[Action<'_>],
    edits: &mut Vec<Edit>,
) -> Result<u8> {
    if let Ok(id) = pool_index(pool, b"Colourise") {
        return Ok(id);
    }
    let id = u8::try_from(pool.len()).map_err(|_| avm1::Error::Limit)?;
    pool.push(b"Colourise");
    edits.push(Edit {
        offset: 0,
        delete: actions[0].end,
        insert: avm1::encode_pool(pool)?,
    });
    Ok(id)
}

fn find_colour_call(
    expr: &[Action<'_>],
    colour_enum: Option<u16>,
    members: [Option<u16>; 2],
    com: Option<u16>,
    apply: Option<u16>,
) -> Result<Option<(usize, usize, usize)>> {
    if !member(expr[0], expr[1], &[colour_enum]) || !member(expr[2], expr[3], &members) {
        return Ok(None);
    }
    let Some((initial, size, value)) = number(expr[4]) else {
        return Ok(None);
    };
    if value != 2.0 || !is_const(expr[4].body.get(initial + size..).unwrap_or_default(), com) {
        return Ok(None);
    }
    let Some(at) = expr
        .iter()
        .position(|action| action.opcode == avm1::PUSH && is_const(action.body, apply))
    else {
        return Ok(None);
    };
    if expr.get(at + 1).is_none_or(|action| action.opcode != 0x52) {
        return Ok(None);
    }
    if expr[at].body.first() != Some(&8) {
        return Err(Error::Invalid("playerListColour: 常量类型有误".into()));
    }
    Ok(Some((
        expr[4].offset + 3 + initial,
        size,
        expr[at].offset + 4,
    )))
}

fn member(push: Action<'_>, member: Action<'_>, expected: &[Option<u16>]) -> bool {
    push.opcode == avm1::PUSH
        && member.opcode == 0x4e
        && push
            .body
            .strip_prefix(&[4, 1])
            .is_some_and(|rest| expected.iter().any(|&index| is_const(rest, index)))
}

fn is_const(bytes: &[u8], index: Option<u16>) -> bool {
    let value = match bytes {
        [8, v] => Some(u16::from(*v)),
        [9, lo, hi] => Some(u16::from_le_bytes([*lo, *hi])),
        _ => None,
    };
    value.is_some() && value == index
}

fn number(action: Action<'_>) -> Option<(usize, usize, f64)> {
    if action.opcode != avm1::PUSH {
        return None;
    }
    let (kind, rest) = action.body.split_first()?;
    match kind {
        7 => Some((1, 4, f64::from(i32::from_le_bytes(*rest.first_chunk()?)))),
        6 => {
            let mut bytes: [u8; 8] = *rest.first_chunk()?;
            bytes.rotate_left(4);
            Some((1, 8, f64::from_le_bytes(bytes)))
        }
        _ => None,
    }
}
