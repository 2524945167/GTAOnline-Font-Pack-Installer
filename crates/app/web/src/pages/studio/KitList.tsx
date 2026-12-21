import { BookOpen, Plus } from "lucide-react";
import { useState } from "react";
import { api } from "../../api/commands";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { Field } from "../../components/Field";
import { t } from "../../i18n";
import { useStudio } from "../../state/studio";
import s from "./KitList.module.css";

const validId = (id: string) => /^[a-z0-9][a-z0-9-]*$/.test(id);

function CreateDialog({ open, onClose }: { open: boolean; onClose(): void }) {
  const create = useStudio((x) => x.create);
  const [id, setId] = useState("");
  const [name, setName] = useState("");
  const ok = validId(id) && name.trim().length > 0;
  return (
    <Dialog
      open={open}
      onClose={onClose}
      title={t("新建组件")}
      actions={
        <>
          <Button onClick={onClose}>{t("取消")}</Button>
          <Button
            variant="primary"
            disabled={!ok}
            onClick={() => {
              create(id, name.trim());
              onClose();
            }}
          >
            {t("创建")}
          </Button>
        </>
      }
    >
      <div className={s.form}>
        <Field label={t("名称")} value={name} autoFocus onChange={(e) => setName(e.target.value)} />
        <Field
          label="ID"
          mono
          value={id}
          hint={t("小写字母、数字和连字符，导入后不能改")}
          onChange={(e) => setId(e.target.value.toLowerCase())}
        />
      </div>
    </Dialog>
  );
}

export function KitList() {
  const { kits, id, open } = useStudio();
  const [creating, setCreating] = useState(false);
  return (
    <aside className={s.list}>
      <Button className={s.new} onClick={() => setCreating(true)}>
        <Plus />
        {t("新建组件")}
      </Button>
      <Button className={s.new} variant="ghost" onClick={() => api.reveal("guide")}>
        <BookOpen />
        {t("制作说明")}
      </Button>
      {kits.map((k) => (
        <button key={k.id} className={s.item} aria-current={k.id === id} onClick={() => open(k.id)}>
          <span>{k.name}</span>
          <small>{k.id}</small>
        </button>
      ))}
      <CreateDialog open={creating} onClose={() => setCreating(false)} />
    </aside>
  );
}
