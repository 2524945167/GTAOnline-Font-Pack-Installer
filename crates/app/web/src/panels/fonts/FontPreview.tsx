import { useEffect, useState } from "react";
import { api } from "../../api/commands";
import { currentLang } from "../../i18n";
import { useStore } from "../../state/store";
import { GlyphLine, type GlyphSet } from "./GlyphLine";
import s from "./Fonts.module.css";

const BODY: Record<string, string> = { zh_CN: "前往洛圣都国际机场。", jp: "ロスサントス国際空港へ向かえ。", ko: "로스 산토스 국제공항으로 가십시오." };
const LIB: Record<string, string> = { jp: "japanese_pc", ko: "korean_pc" };
const EN = "Go to Los Santos International Airport.";
const SUB = ["迈克尔：你到底想干什么？", "Michael: What do you want?"];
const FACE = "Chalet-LondonNineteenSixty";
const cache = new Map<string, GlyphSet>();

/** Fetches the outlines once per kit, file, face and text; later renders read the cache. */
function useGlyphs(kit: string, file: string, face: string, text: string) {
  const key = `${kit}|${file}|${face}|${text}`;
  const [, bump] = useState(0);
  useEffect(() => {
    if (cache.has(key)) return;
    api.glyphs({ kit, file, face, text }).then((r) => {
      cache.set(key, r);
      bump((n) => n + 1);
    }, () => {});
  }, [key, kit, file, face, text]);
  return cache.get(key) ?? null;
}

export function FontPreview() {
  const { model, params } = useStore();
  useStore((x) => x.rev);
  const gta6 = model!.active(model!.item("font-style"))?.id === "gta6";
  const kit = gta6 ? "base-gta6" : "base";
  const subKit = gta6 ? "base-gta6" : "bilingual-subtitles";
  const bilingual = model!.active(model!.item("font-mode"))?.id === "bilingual" && !!model!.kit(subKit);
  const body = BODY[currentLang()] ?? BODY.zh_CN;
  const bs = Number(params.bodyFontPercent ?? 100) / 100;
  const es = Number(params.enFontPercent ?? 100) / 100;
  const main = useGlyphs(kit, `font_lib_${LIB[currentLang()] ?? "chinesesimp_pc"}.gfx`, FACE, body);
  const sub0 = useGlyphs(subKit, "subtitle-faces.gfx", "$Sans2", SUB[0]);
  const sub1 = useGlyphs(subKit, "subtitle-faces.gfx", "$Sans2", SUB[1]);
  const en = useGlyphs(kit, "font_lib_efigs_pc.gfx", FACE, EN);
  return (
    <div className={s.preview}>
      {bilingual ? (
        <div className={s.sub}>
          <GlyphLine set={sub0} text={SUB[0]} height={24} scale={bs} />
          <GlyphLine set={sub1} text={SUB[1]} height={24} scale={es} />
        </div>
      ) : (
        <GlyphLine set={main} text={body} height={24} scale={bs} />
      )}
      <GlyphLine set={en} text={EN} height={24} scale={es} />
    </div>
  );
}
