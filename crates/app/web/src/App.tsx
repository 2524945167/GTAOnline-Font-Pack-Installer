import { lazy, Suspense, useEffect, useState } from "react";
import { api } from "./api/commands";
import { TextMenu } from "./components/TextMenu";
import { Toast } from "./components/Toast";
import { Tooltip } from "./components/Tooltip";
import { FeaturePage } from "./features/FeaturePage";
import { t } from "./i18n";
import { JobDialog } from "./jobs/JobDialog";
import { PendingDialog } from "./jobs/PendingDialog";
import { UpdateDialog } from "./jobs/UpdateDialog";
import { ActionBar } from "./layout/ActionBar";
import { Sidebar } from "./layout/Sidebar";
import { TitleBar } from "./layout/TitleBar";
import { Mine } from "./pages/Mine";
import { Overview } from "./pages/Overview";
import { Search } from "./pages/Search";
import { Settings } from "./pages/Settings";
import { Updates } from "./pages/Updates";
import { useStore } from "./state/store";
import s from "./App.module.css";

const Studio = lazy(() => import("./pages/studio/Studio").then((m) => ({ default: m.Studio })));

function Page() {
  const { st, route, query } = useStore();
  if (query.trim()) return <Search />;
  if (route.startsWith("page:")) {
    const page = st?.features?.pages.find((p) => `page:${p.id}` === route);
    if (page) return <FeaturePage page={page} />;
  }
  const pages: Record<string, React.ComponentType> = { mine: Mine, studio: Studio, settings: Settings, updates: Updates };
  const View = pages[route] ?? Overview;
  return <View />;
}

/** Dropping a .gtakit anywhere in the window starts its import. */
function useDropImport() {
  const notify = useStore((x) => x.notify);
  const [over, setOver] = useState(false);
  useEffect(() => {
    let depth = 0;
    const files = (e: DragEvent) => e.dataTransfer?.types.includes("Files");
    const enter = (e: DragEvent) => files(e) && (e.preventDefault(), ++depth, setOver(true));
    const leave = (e: DragEvent) => files(e) && --depth <= 0 && ((depth = 0), setOver(false));
    // Anything else dropped here, such as a link, would replace the page.
    const overFn = (e: DragEvent) => {
      e.preventDefault();
      if (!files(e) && e.dataTransfer) e.dataTransfer.dropEffect = "none";
    };
    const drop = (e: DragEvent) => {
      e.preventDefault();
      depth = 0;
      setOver(false);
      const f = e.dataTransfer?.files[0];
      if (!f) return;
      if (!f.name.toLowerCase().endsWith(".gtakit")) return notify(t("只能导入 .gtakit 文件"));
      api.kitUpload(f).catch((err: Error) => notify(err.message));
    };
    addEventListener("dragenter", enter);
    addEventListener("dragleave", leave);
    addEventListener("dragover", overFn);
    addEventListener("drop", drop);
    return () => {
      removeEventListener("dragenter", enter);
      removeEventListener("dragleave", leave);
      removeEventListener("dragover", overFn);
      removeEventListener("drop", drop);
    };
  }, [notify]);
  return over;
}

export function App() {
  const { st, fatal, route } = useStore();
  const dropping = useDropImport();
  const showBar = !!st && !["settings", "updates", "studio"].includes(route);
  return (
    <div className={s.app}>
      <TitleBar />
      <Sidebar />
      <main className={s.main}>
        <div className={s.scroll} key={route}>
          <div className={`${s.content} ${route === "studio" ? s.wide : ""}`}>
            <Suspense>{st ? <Page /> : <div className={s.boot}>{fatal ?? t("正在连接")}</div>}</Suspense>
          </div>
        </div>
        {showBar && <ActionBar />}
      </main>
      <JobDialog />
      <PendingDialog />
      <UpdateDialog />
      <Toast />
      <TextMenu />
      <Tooltip />
      {dropping && <div className={s.drop}>{t("松开即可导入 kit")}</div>}
    </div>
  );
}
