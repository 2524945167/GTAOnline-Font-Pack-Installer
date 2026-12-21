import { CircleCheck, Download, ExternalLink } from "lucide-react";
import { api } from "../api/commands";
import { Button } from "../components/Button";
import { Row, Section } from "../components/Section";
import { PageHeader } from "../features/PageHeader";
import { notesOf, t } from "../i18n";
import { canPostpone, updating, useStore } from "../state/store";
import s from "./Updates.module.css";

/** Checks again, starts a postponed update and shows what changed (see UpdateDialog). */
export function Updates() {
  const { update: u, notify, runUpdate } = useStore();
  const fail = (e: Error) => notify(e.message);
  const state = u?.state ?? "checking";
  const notes = notesOf(u?.notes);
  const title = updating(u)
    ? t("新版本 Rust {0}", u!.latest ?? "")
    : state === "error"
      ? t("检查更新失败")
      : state === "none"
        ? t("已是最新版本")
        : t("正在检查更新…");
  return (
    <>
      <PageHeader icon={<Download />} title={t("更新")} subtitle={`Rust ${u?.current ?? ""}`} />
      <Section>
        <Row
          icon={state === "none" ? <CircleCheck style={{ color: "var(--ok)" }} /> : undefined}
          title={title}
          desc={state === "error" ? u?.error : u?.date ? new Date(u.date).toLocaleDateString() : undefined}
          control={
            <>
              <Button variant="ghost" onClick={() => api.updatePage().catch(fail)}>
                <ExternalLink />
                GitHub
              </Button>
              {updating(u) ? (
                <Button variant="primary" disabled={!canPostpone(u!)} onClick={runUpdate}>
                  {t("立即更新")}
                </Button>
              ) : (
                <Button disabled={state === "checking" || state === "idle"} onClick={runUpdate}>
                  {t("检查更新")}
                </Button>
              )}
            </>
          }
        />
      </Section>
      {notes.length > 0 && (
        <Section title={t("更新内容")}>
          <ul className={s.notes}>
            {notes.map((n) => (
              <li key={n}>{n}</li>
            ))}
          </ul>
        </Section>
      )}
    </>
  );
}
