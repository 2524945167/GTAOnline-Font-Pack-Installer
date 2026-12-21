import { RotateCcw } from "lucide-react";
import { api } from "../api/commands";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { t } from "../i18n";
import { useStore } from "../state/store";

export function RestoreDialog({ open, onClose }: { open: boolean; onClose(): void }) {
  const { st, notify } = useStore();
  const custom = !!st?.backupCustom;
  const go = () => {
    onClose();
    api.restore().catch((e: Error) => notify(e.message));
  };
  return (
    <Dialog
      open={open}
      onClose={onClose}
      icon={<RotateCcw />}
      title={t(custom ? "还原到备份？" : "还原原版？")}
      subtitle={t(custom ? "游戏文件会回到首次安装前的状态" : "会移除全部已安装功能，游戏文件回到原版")}
      actions={
        <>
          <Button onClick={onClose}>{t("取消")}</Button>
          <Button variant="primary" onClick={go}>
            {t("还原")}
          </Button>
        </>
      }
    />
  );
}
