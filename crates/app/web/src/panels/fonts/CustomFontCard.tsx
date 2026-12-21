import { FolderOpen } from "lucide-react";
import { useEffect, useState } from "react";
import { Button } from "../../components/Button";
import { Segmented } from "../../components/Segmented";
import { Tag } from "../../components/Tag";
import { sizeText } from "../../features/KitRow";
import { ParamPanel } from "../../features/ParamPanel";
import { t, text } from "../../i18n";
import { useStore } from "../../state/store";
import { type Choice, LANGS, normalize, type Position, type Recipe, sampleText, useFonts } from "./customFont";
import { GlyphLine } from "./GlyphLine";
import s from "./Fonts.module.css";

const EMPTY: Recipe = { schemaVersion: 1, positions: {} };

/** The player's recipe: edited copy in params, else the installed one. */
export function useRecipe(): [Recipe, (id: string, c: Choice | null) => void] {
  const { params, st, setParam } = useStore();
  const catalog = useFonts((x) => x.catalog);
  const installed = (st?.fontCustomInstalled as { recipe?: Recipe } | null)?.recipe;
  const recipe = normalize((params.font_custom as Recipe) ?? structuredClone(installed ?? EMPTY), catalog);
  const set = (id: string, c: Choice | null) => {
    const positions = { ...recipe.positions };
    if (c) positions[id] = c;
    else delete positions[id];
    setParam("font_custom", { ...recipe, positions });
  };
  return [recipe, set];
}

export function useSizes() {
  const { params, model } = useStore();
  return {
    ...(params.bodyFontPercent != null ? { bodyFontPercent: Number(params.bodyFontPercent) } : {}),
    ...(params.enFontPercent != null ? { enFontPercent: Number(params.enFontPercent) } : {}),
    bilingualSubtitles: !!model?.sel.has("bilingual-subtitles"),
  };
}

function PositionRow({ p }: { p: Position }) {
  const { catalog, fonts, lang, previews, preview, importFont } = useFonts();
  const notify = useStore((x) => x.notify);
  const [recipe, set] = useRecipe();
  const sizes = useSizes();
  const choice = recipe.positions[p.id] ?? { source: "vanilla" };
  const sample = sampleText(p.id, lang);
  const body = { position: p.id, lang, source: choice.source, text: sample, ...(choice.fontId ? { fontId: choice.fontId } : {}), ...sizes };
  const key = JSON.stringify(body);
  const needFont = choice.source === "import" && !choice.fontId;
  useEffect(() => {
    if (!needFont) preview(key, body);
  });
  const result = previews.get(key);
  const sources = catalog!.sources.filter((x) => (p.sources ?? []).includes(x.id));
  const pick = (source: string) => {
    if (source === "vanilla") return set(p.id, null);
    if (source !== "import") return set(p.id, { source });
    const last = [...fonts.keys()].at(-1);
    set(p.id, { source: "import", ...((choice.fontId ?? last) ? { fontId: choice.fontId ?? last } : {}) });
  };
  const doImport = () =>
    importFont().then((f) => f && (notify(`${t("已导入")} ${f.name}`, true), set(p.id, { source: "import", fontId: f.fontId })), (e: Error) => notify(e.message));
  const ready = result && result !== "loading" && !("err" in result) ? result : null;
  const fallback = ready ? Object.entries(ready.glyphSources ?? {}).filter(([, v]) => v !== choice.source && !(choice.source === "import" && (v === "import" || v === choice.fontId))) : [];
  return (
    <li className={s.position}>
      <div className={s.positionHead}>
        <b>{text(p.name)}</b>
        <Segmented
          label={text(p.name)}
          value={choice.source}
          options={sources.map((x) => ({ id: x.id, label: text(x.name), disabled: catalog!.availability?.[x.id] === false }))}
          onChange={pick}
        />
      </div>
      {choice.source === "import" && (
        <div className={s.fontChips}>
          {[...fonts.values()].map((f) => (
            <button key={f.fontId} aria-pressed={f.fontId === choice.fontId} onClick={() => set(p.id, { source: "import", fontId: f.fontId })}>
              {f.name}
            </button>
          ))}
          <button onClick={doImport}>{t("导入字体…")}</button>
        </div>
      )}
      <div className={s.positionPreview}>
        {needFont ? (
          <span className={s.muted}>{t("先导入或选择一个字体")}</span>
        ) : result && result !== "loading" && "err" in result ? (
          <span className={s.bad}>{t("预览加载失败")}</span>
        ) : (
          <GlyphLine set={ready} text={sample} height={22} />
        )}
      </div>
      {ready && (ready.missing.length > 0 || fallback.length > 0) && (
        <p className={s.notes}>
          {ready.missing.length > 0 && (
            <span className={s.bad}>
              {t("缺字")} {[...new Set(ready.missing)].join(" ")}
            </span>
          )}
          {fallback.length > 0 && (
            <span className={s.warn}>
              {new Set(fallback.map(([c]) => c)).size} {t("个字符回退到")}{" "}
              {[...new Set(fallback.map(([, v]) => text(catalog!.sources.find((x) => x.id === v)?.name) || v))].join("、")}
            </span>
          )}
        </p>
      )}
    </li>
  );
}

function Library() {
  const { fonts, importFont, removeFont, catalog } = useFonts();
  const notify = useStore((x) => x.notify);
  const [recipe] = useRecipe();
  const [asking, setAsking] = useState<string | null>(null);
  const del = (id: string) => {
    const users = catalog!.positions.filter((p) => recipe.positions[p.id]?.fontId === id).map((p) => text(p.name));
    if (users.length) return notify(t("这些位置正在使用这个字体，请先改成其他来源：") + users.join("、"));
    if (asking !== id) return setAsking(id);
    setAsking(null);
    removeFont(id).then(() => notify(t("已删除导入的字体"), true), (e: Error) => notify(e.message));
  };
  return (
    <div className={s.library}>
      <div className={s.libraryHead}>
        <b>{t("已导入字体")}</b>
        <Button size="sm" onClick={() => importFont().catch((e: Error) => notify(e.message))}>
          <FolderOpen />
          {t("导入字体…")}
        </Button>
      </div>
      {fonts.size === 0 && <small className={s.muted}>{t("还没有导入字体。支持 TTF / OTF。")}</small>}
      {[...fonts.values()].map((f) => (
        <div key={f.fontId} className={s.font}>
          <b>{f.name}</b>
          {f.type && <Tag>{f.type.toUpperCase()}</Tag>}
          {f.coverage?.map((c) => (
            <Tag key={c.lang} tone={c.missing?.length ? "bad" : "ok"}>
              {LANGS.find(([l]) => l === c.lang)?.[1] ?? c.lang} {c.missing?.length ? `−${c.missing.length}` : "✓"}
            </Tag>
          ))}
          <Button size="sm" variant="ghost" onClick={() => del(f.fontId)}>
            {t(asking === f.fontId ? "确认删除" : "删除")}
          </Button>
        </div>
      ))}
    </div>
  );
}

function PlanLine() {
  const { plan, planKey, runPlan, catalog } = useFonts();
  const [recipe] = useRecipe();
  const sizes = useSizes();
  const body = { font_custom: recipe, ...sizes };
  const stale = plan && !("run" in plan) && planKey !== JSON.stringify(body);
  const need = catalog!.positions.find((p) => recipe.positions[p.id]?.source === "import" && !recipe.positions[p.id]?.fontId);
  if (need) return <p className={s.bad}>{text(need.name) + t("：请选择导入的字体")}</p>;
  if (plan && "run" in plan) return <p className={s.muted}>{t("正在计算体积…")}</p>;
  return (
    <p className={s.plan}>
      {plan && !stale && "files" in plan && (
        <span>
          {t("将生成")} {plan.files} {t("个文件")} · {sizeText(plan.bytes)}
        </span>
      )}
      {plan && !stale && "err" in plan && <span className={s.bad}>{plan.err}</span>}
      <Button size="sm" variant="ghost" onClick={() => runPlan(body)}>
        {t(plan && !stale ? "重新计算" : "计算体积")}
      </Button>
      <small className={s.muted}>{t("可能需要一分钟，期间预览会暂停；安装时会再次检查")}</small>
    </p>
  );
}

export function CustomFontCard() {
  const { catalog, lang, load } = useFonts();
  useEffect(load, [load]);
  if (!catalog) return <p className={s.muted}>{t("正在读取自定义字体目录…")}</p>;
  return (
    <div className={s.custom}>
      <ParamPanel kitId="base" />
      <div className={s.langBar}>
        <span>{t("预览语言")}</span>
        <Segmented label={t("预览语言")} value={lang} options={LANGS.map(([id, label]) => ({ id, label }))} onChange={(l) => useFonts.setState({ lang: l })} />
      </div>
      <ul className={s.positions}>
        {catalog.positions.map((p) => (
          <PositionRow key={p.id} p={p} />
        ))}
      </ul>
      <Library />
      <PlanLine />
    </div>
  );
}
