import { Lock, Settings as Gear } from "lucide-react";
import { useState } from "react";
import { api } from "../api/commands";
import type { Lang } from "../api/types";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { Row, Section } from "../components/Section";
import { Segmented } from "../components/Segmented";
import { Switch } from "../components/Switch";
import { PageHeader } from "../features/PageHeader";
import { LANG_NAMES, t } from "../i18n";
import { useStore } from "../state/store";
import { useTheme } from "../theme/useTheme";

function RedMode() {
  const { st, notify } = useStore();
  const [asking, setAsking] = useState(false);
  if (!st) return null;
  const set = (on: boolean) => {
    setAsking(false);
    api.settings({ redMode: on }).catch((e: Error) => notify(e.message));
  };
  return (
    <>
      <Row
        title={t("红玩模式")}
        desc={t(
          st.license
            ? "已有授权令牌：全部组件都会显示，也不会加战局锁"
            : "打开后显示更多组件。安装时会自动加上战局锁，进不了公开战局，只能和同样开着红玩模式的玩家一起玩",
        )}
        control={<Switch checked={!!st.redMode} onChange={(on) => (on ? setAsking(true) : set(false))} label={t("红玩模式")} />}
      />
      <Dialog
        open={asking}
        onClose={() => setAsking(false)}
        icon={<Lock />}
        title={t("打开红玩模式？")}
        subtitle={t(
          "下次安装时会加上战局锁：进不了公开战局，只能和同样开着红玩模式、游戏版本相同的玩家一起玩。关掉红玩模式再安装一次，就能去掉战局锁",
        )}
        actions={
          <>
            <Button onClick={() => setAsking(false)}>{t("取消")}</Button>
            <Button variant="primary" onClick={() => set(true)}>
              {t("打开")}
            </Button>
          </>
        }
      />
    </>
  );
}

export function Settings() {
  const { st, notify } = useStore();
  const [theme, setTheme] = useTheme();
  if (!st) return null;
  const fail = (e: Error) => notify(e.message);
  const languages = [{ id: "auto", label: t("跟随系统") }, ...(Object.keys(LANG_NAMES) as Lang[]).map((l) => ({ id: l, label: LANG_NAMES[l] }))];
  return (
    <>
      <PageHeader icon={<Gear />} title={t("设置")} />
      <Section>
        <Row title={t("程序语言")} desc={t("切换后立即生效并自动保存")}>
          <Segmented
            label={t("程序语言")}
            value={st.languageMode === "auto" ? "auto" : st.language}
            options={languages}
            onChange={(id) => api.settings({ language: id as Lang | "auto" }).catch(fail)}
          />
        </Row>
        <Row
          title={t("外观")}
          control={
            <Segmented
              label={t("外观")}
              value={theme}
              options={[
                { id: "dark", label: t("深色") },
                { id: "light", label: t("浅色") },
              ]}
              onChange={(id) => setTheme(id as "dark" | "light")}
            />
          }
        />
      </Section>
      <Section>
        <RedMode />
      </Section>
      <Section>
        <Row
          title={t("校验游戏文件")}
          desc={t("关闭后，游戏文件不是原版时只提示，安装时保留其他工具加进 update.rpf 和 update2.rpf 的内容")}
          control={
            <Switch
              checked={st.verifyGameFiles !== false}
              onChange={(on) => api.settings({ verifyGameFiles: on }).catch(fail)}
              label={t("校验游戏文件")}
            />
          }
        />
        <Row
          title={t("双击 .gtakit 文件时用本安装器打开")}
          desc={t(st.assoc.available ? "只对当前 Windows 用户生效，随时可以关闭" : "从安装器程序运行时可用")}
          control={<Switch checked={st.assoc.on} disabled={!st.assoc.available} onChange={(on) => api.assoc(on).catch(fail)} />}
        />
        {st.license && <Row title={t("授权令牌")} desc={t("已授权，编号 {0}", st.license)} />}
      </Section>
    </>
  );
}
