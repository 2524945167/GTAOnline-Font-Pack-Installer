import { FilePlus, Search, X } from "lucide-react";
import { useState } from "react";
import { type GameFile, studio } from "../../api/studio";
import { Button } from "../../components/Button";
import { sizeText } from "../../features/KitRow";
import { t } from "../../i18n";
import { useStore } from "../../state/store";
import { useStudio } from "../../state/studio";
import { onlineRisk } from "./onlineLock";
import { Tag } from "../../components/Tag";
import s from "./FilesTab.module.css";

function GameBrowser() {
  const { id, refreshFiles } = useStudio();
  const notify = useStore((x) => x.notify);
  const [q, setQ] = useState("");
  const [hits, setHits] = useState<GameFile[]>([]);
  const [view, setView] = useState<{ path: string; text?: string; binary: boolean; size: number } | null>(null);
  const search = () => q.trim() && studio.search(q.trim()).then(setHits, (e: Error) => notify(e.message));
  const open = (f: GameFile) => studio.read(f.path).then((r) => setView({ path: f.path, ...r }), (e: Error) => notify(e.message));
  const extract = (path: string) =>
    studio.extract(id!, path).then(
      (r) => {
        notify(t("已提取，配置里用 {0} 引用", r.added), true);
        refreshFiles();
      },
      (e: Error) => notify(e.message),
    );
  return (
    <section className={s.browser}>
      <h3>{t("游戏文件")}</h3>
      <form
        className={s.search}
        onSubmit={(e) => {
          e.preventDefault();
          search();
        }}
      >
        <Search />
        <input value={q} placeholder={t("按文件名或路径搜索，例如 hudcolor.dat")} onChange={(e) => setQ(e.target.value)} />
        <Button size="sm" type="submit">
          {t("搜索")}
        </Button>
      </form>
      <div className={s.split}>
        <ul className={s.hits}>
          {hits.map((f) => (
            <li key={f.path}>
              <button aria-current={view?.path === f.path} onClick={() => open(f)} data-tip={f.path}>
                <code>
                  <bdi>{f.path}</bdi>
                </code>
                {onlineRisk(f.path) === "lock" && <Tag tone="bad">{t("线上锁")}</Tag>}
                <small>{sizeText(f.size)}</small>
              </button>
            </li>
          ))}
        </ul>
        {view && (
          <div className={s.preview}>
            <header>
              <code>{view.path}</code>
              <Button size="sm" onClick={() => extract(view.path)}>
                {t("提取到组件")}
              </Button>
            </header>
            <pre className="selectable">{view.binary ? t("二进制文件（{0}）", sizeText(view.size)) : view.text}</pre>
          </div>
        )}
      </div>
    </section>
  );
}

export function FilesTab() {
  const { id, files, refreshFiles } = useStudio();
  const notify = useStore((x) => x.notify);
  const add = () => studio.addFiles(id!).then(refreshFiles, (e: Error) => notify(e.message));
  const drop = (path: string) => studio.removeFile(id!, path).then(refreshFiles, (e: Error) => notify(e.message));
  return (
    <div className={s.tab}>
      <p className={s.hint}>{t("组件自带的文件放在 data/ 下，在操作的配置里写 kit:data/… 引用")}</p>
      {files.length > 0 && (
        <ul className={s.files}>
          {files.map((f) => (
            <li key={f.path}>
              <code className="selectable">kit:{f.path}</code>
              <small>{sizeText(f.size)}</small>
              <Button size="sm" variant="ghost" onClick={() => drop(f.path)} tip={t("移除")}>
                <X />
              </Button>
            </li>
          ))}
        </ul>
      )}
      <Button onClick={add}>
        <FilePlus />
        {t("添加文件…")}
      </Button>
      <GameBrowser />
    </div>
  );
}
