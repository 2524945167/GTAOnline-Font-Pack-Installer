import { getDefaultRegistry } from "@rjsf/core";
import { ADDITIONAL_PROPERTY_FLAG, type FieldProps } from "@rjsf/utils";
import { X } from "lucide-react";
import { Button } from "../../components/Button";
import { ColorButton } from "../../components/ColorButton";
import { Select } from "../../components/Select";
import { t, text } from "../../i18n";
import { useStudio } from "../../state/studio";
import s from "./OpForm.module.css";

const { ArrayField } = getDefaultRegistry().fields;
const WHITE = [255, 255, 255, 255];

/** A color is either fixed, or a whole-value reference such as `{{p1}}` to one of the component's color parameters. */
function ColorField({ schema, formData, required, fieldPathId, onChange }: FieldProps) {
  // A map entry has its own remove button.
  const clearable = formData != null && !required && !(ADDITIONAL_PROPERTY_FLAG in schema);
  const params = useStudio((x) => x.draft?.params)?.filter((p) => p.type === "color") ?? [];
  const alpha = schema["x-color" as keyof typeof schema] === "rgba";
  const fallback = alpha ? WHITE : WHITE.slice(0, 3);
  const put = (v: unknown) => onChange(v, fieldPathId.path);
  const reference = typeof formData === "string" ? formData : "";
  const color = Array.isArray(formData) && formData.length >= 3 && formData.every(Number.isFinite) ? (formData as number[]) : null;
  const sources = params.map((p) => ({ value: `{{${p.id}}}`, label: `${text(p.label)} (${p.id})` }));
  if (reference && !sources.some((o) => o.value === reference)) sources.push({ value: reference, label: reference });
  return (
    <div className={s.color}>
      {sources.length > 0 && (
        <Select
          className={s.source}
          label={t("颜色来源")}
          value={reference}
          options={[{ value: "", label: t("固定颜色") }, ...sources.map((o) => ({ value: o.value, label: t("用参数：{0}", o.label) }))]}
          onChange={(v) => put(v || fallback)}
        />
      )}
      {reference ? null : color ? (
        <ColorButton value={color} fallback={fallback} alpha={alpha} align="start" onChange={put} />
      ) : (
        <Button size="sm" onClick={() => put(fallback)}>
          {t("选择颜色")}
        </Button>
      )}
      {clearable && (
        <button type="button" className={s.icon} data-tip={t("清空")} aria-label={t("清空")} onClick={() => put(undefined)}>
          <X size={14} />
        </button>
      )}
    </div>
  );
}

/** Replaces rjsf's list field so that lists marked `x-color` in the catalog get a color picker. */
export function ListOrColor(props: FieldProps) {
  return "x-color" in props.schema ? <ColorField {...props} /> : <ArrayField {...props} />;
}
