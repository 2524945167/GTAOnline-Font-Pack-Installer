use std::path::Path;

use fontkit::PLATFORMS;
use serde::Serialize;

use super::{
    imports::{FontRecord, list_imports},
    recipe::Source,
};

pub const BODY: &str = "$Font2";
pub const COND: &str = "$Font2_cond";
pub const SIGN: &str = "$Font5";
pub const CASH: &str = "$gtaCash";
pub const TIMER: &str = "$Font2_cond_MPTimer";
pub const FONTMAP: &str = r"update.rpf\common\data\ui\fontmap.xml";
pub const GAME_BUILD: &str = engine::baseline::GAME_BUILD;

pub fn library_path(lang: &str) -> String {
    format!(r"update.rpf\x64\data\cdimages\scaleform_platform_pc.rpf\font_lib_{lang}_pc.gfx")
}

/// Auxiliary vanilla font libraries queried when resolving original efigs mappings.
pub const VANILLA_AUX_LIBRARIES: &[&str] = &[
    r"update.rpf\x64\data\cdimages\scaleform_generic.rpf\font_lib_efigs.gfx",
    r"update.rpf\x64\data\cdimages\scaleform_generic.rpf\font_lib_web.gfx",
    r"update.rpf\x64\data\cdimages\scaleform_generic.rpf\font_lib_heists.gfx",
    r"update.rpf\x64\data\cdimages\scaleform_generic.rpf\font_lib_taxi.gfx",
    r"update.rpf\x64\data\cdimages\scaleform_generic.rpf\font_lib_typewriter.gfx",
    r"update.rpf\x64\data\cdimages\scaleform_generic_2.rpf\font_lib_heist4.gfx",
    r"update.rpf\x64\data\cdimages\scaleform_frontend.rpf\font_lib_sc.gfx",
    r"update.rpf\x64\data\cdimages\scaleform_frontend.rpf\font_lib_editor.gfx",
];

#[derive(Clone, Copy, Serialize)]
struct Labels {
    #[serde(rename = "zh_CN")]
    zh: &'static str,
    en: &'static str,
    jp: &'static str,
    ko: &'static str,
}

const fn labels([zh, en, jp, ko]: [&'static str; 4]) -> Labels {
    Labels { zh, en, jp, ko }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Place,
    Text,
    Cash,
    Timer,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Position {
    pub id: &'static str,
    name: Labels,
    pub kind: Kind,
    pub aliases: &'static [&'static str],
    pub legacy_ids: &'static [&'static str],
    sources: &'static [Source],
}

impl Position {
    pub const fn primary_alias(&self) -> &'static str {
        self.aliases[0]
    }
}

const SOURCES: &[Source] = &[
    Source::Vanilla,
    Source::Classic,
    Source::Gta6,
    Source::Import,
];

const fn position(
    id: &'static str,
    name: [&'static str; 4],
    kind: Kind,
    aliases: &'static [&'static str],
    legacy_ids: &'static [&'static str],
) -> Position {
    Position {
        id,
        name: labels(name),
        kind,
        aliases,
        legacy_ids,
        sources: SOURCES,
    }
}

/// Partition of all 32 customizable vanilla fontmap aliases (excluding `$RockstarTAG`
/// and `$GTAVLeaderboard`, which remain untouched across all packs).
pub static POSITIONS: &[Position] = &[
    position(
        "general_ui",
        [
            "通用界面、帮助提示、字幕",
            "General UI, help prompts & subtitles",
            "共通UI・ヘルプ・字幕",
            "공통 UI · 도움말 · 자막",
        ],
        Kind::Text,
        &[
            BODY,
            "$SOCIAL_CLUB_COND_REG",
            "$WebFont1_Hbold",
            "$WebFont2_Hitalic",
            "$WebFont3_Times",
            "$WebFont4_Courier",
            "$WebFont5_BellGothic",
            "$Courier",
            "$HelveticaBLK",
            "$HelveticaBLKI",
            "$Machine",
            "$Lubalin",
            "$Bookman",
            "$EngraversOldEnglish",
            "$Stencil",
            "$Times",
            "$HandstyleHeist",
            "$AnnaSC",
            "$Taxi_font",
            "$Subtract",
        ],
        &["subtitles", "hud_help"],
    ),
    position(
        "hud_places",
        [
            "区域、街区、街道、载具名",
            "Area, district, street & vehicle names",
            "エリア・地区・通り・乗り物名",
            "지역 · 지구 · 도로 · 이동 수단 이름",
        ],
        Kind::Place,
        &[SIGN, "$Mistral"],
        &["hud_area", "hud_district", "hud_street", "hud_vehicle"],
    ),
    position(
        "condensed",
        [
            "玩家列表、等级与窄体标题",
            "Player list, rank & condensed titles",
            "プレイヤー一覧・ランク・長体見出し",
            "플레이어 목록 · 랭크 · 장체 제목",
        ],
        Kind::Text,
        &[
            COND,
            "$Font2_cond_NOT_GAMERNAME",
            "$SOCIAL_CLUB_COND_BOLD",
            "$TradeGothic",
        ],
        &["player_list", "player_rank"],
    ),
    position(
        "cash",
        [
            "金钱、任务大字与倒计时",
            "Cash, mission banners & countdowns",
            "所持金・ミッション見出し・カウントダウン",
            "현금 · 임무 배너 · 카운트다운",
        ],
        Kind::Cash,
        &[CASH, "$Bauhaus", "$Stenberg", "$Redemption"],
        &[],
    ),
    position(
        "timer",
        [
            "计时器与等宽数字",
            "Timers & fixed-width numbers",
            "タイマー・等幅数字",
            "타이머 · 고정폭 숫자",
        ],
        Kind::Timer,
        &[TIMER, "$FixedWidthNumbers"],
        &[],
    ),
];

#[derive(Serialize)]
struct SourceLabel {
    id: Source,
    name: Labels,
}

#[derive(Serialize)]
struct Availability {
    vanilla: bool,
    classic: bool,
    gta6: bool,
    import: bool,
}

#[derive(Serialize)]
struct Sizes {
    min: u32,
    max: u32,
    step: u32,
    default: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    pub schema_version: u8,
    pub game_build: &'static str,
    platforms: &'static [&'static str],
    positions: &'static [Position],
    availability: Availability,
    pub fonts: Vec<FontRecord>,
    sizes: Sizes,
    sources: [SourceLabel; 4],
}

pub fn catalog(backup: &Path, kits: &Path) -> Catalog {
    let root = kits.join("base");
    let entry = |id, name| SourceLabel {
        id,
        name: labels(name),
    };
    Catalog {
        schema_version: 1,
        game_build: GAME_BUILD,
        platforms: PLATFORMS,
        positions: POSITIONS,
        availability: Availability {
            vanilla: backup.join("update.rpf").exists(),
            classic: root.join("base/data/fontmap.xml").exists(),
            gta6: root.join("base-gta6/data/fontmap.xml").exists(),
            import: cfg!(windows),
        },
        fonts: list_imports(backup),
        sizes: Sizes {
            min: 85,
            max: 115,
            step: 5,
            default: 100,
        },
        sources: [
            entry(
                Source::Vanilla,
                ["游戏原版", "Original game", "ゲーム標準", "게임 기본"],
            ),
            entry(
                Source::Classic,
                ["旧版本", "Classic pack", "旧バージョン", "이전 버전"],
            ),
            entry(
                Source::Gta6,
                ["GTA6 风格", "GTA6 style", "GTA6 風", "GTA6 스타일"],
            ),
            entry(
                Source::Import,
                [
                    "导入字体",
                    "Imported font",
                    "読み込んだフォント",
                    "가져온 글꼴",
                ],
            ),
        ],
    }
}
