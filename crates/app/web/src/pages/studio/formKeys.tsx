import type { ArrayFieldItemTemplateProps, FieldTemplateProps, RJSFSchema, TitleFieldProps } from "@rjsf/utils";
import { ADDITIONAL_PROPERTY_FLAG } from "@rjsf/utils";
import { createContext, useContext } from "react";
import { t } from "../../i18n";
import s from "./OpForm.module.css";

/** What encloses the current field: a map entry (`key`) or a list item (`item`, from 1), and how many map entries in total. */
const Entry = createContext<{ key?: string; item?: number; depth: number }>({ depth: 0 });

/** rjsf labels a map entry's value with its key and a list item "<list name>-<n>"; the form shows both on its own. */
const useRepeated = (label: string) => {
  const { key, item } = useContext(Entry);
  return label === key || (item !== undefined && label.endsWith(`-${item}`));
};

/** rjsf names a freshly added entry `newKey`, `newKey-1`…; such an entry still needs its real key. */
const UNNAMED = /^newKey(-\d+)?$/;

export interface KeyInfo {
  label: string;
  example?: string;
}

/** Meaning and example of the author-chosen keys, outermost level first. */
export function keyInfo(schema: RJSFSchema): KeyInfo[] {
  const fixed = new Set<string>();
  JSON.stringify(schema, (k, v) => {
    if (k === "properties") for (const name of Object.keys(v)) fixed.add(name);
    return v;
  });
  const example = (node: unknown, depth: number): string | undefined => {
    if (typeof node !== "object" || !node || Array.isArray(node)) return undefined;
    for (const [k, v] of Object.entries(node)) {
      const own = !fixed.has(k);
      const hit = own && !depth ? k : example(v, own ? depth - 1 : depth);
      if (hit) return hit;
    }
  };
  const labels = (schema["x-keys" as keyof RJSFSchema] as string[] | undefined) ?? [];
  return labels.map((label, i) => ({ label, example: example(schema.examples && (schema.examples as unknown[])[0], i) }));
}

export function FieldLabel({ id, label, required }: { id: string; label: string; required?: boolean }) {
  const repeated = useRepeated(label);
  if (!label || repeated) return null;
  return (
    <label className={s.key} htmlFor={id}>
      {label}
      {required && " *"}
    </label>
  );
}

export function FieldTitle({ id, title, required }: TitleFieldProps) {
  if (useRepeated(title)) return null;
  return (
    <legend id={id}>
      {title}
      {required && " *"}
    </legend>
  );
}

export function Field(props: FieldTemplateProps) {
  const { id, label, required, description, children, errors, help, hidden, schema } = props;
  if (hidden) return <div hidden>{children}</div>;
  // rjsf expects list fields to draw their own label; the color field leaves it to this template.
  const displayLabel = props.displayLabel || "x-color" in schema;
  const content = (
    <>
      {displayLabel && <FieldLabel id={id} label={label} required={required} />}
      {displayLabel && description}
      {children}
      {errors}
      {help}
    </>
  );
  return ADDITIONAL_PROPERTY_FLAG in schema ? <MapEntry {...props}>{content}</MapEntry> : <div className={props.classNames}>{content}</div>;
}

/** One item of a list: its number, its value, and the move and remove buttons. */
export function ListItem({ children, buttonsProps, hasToolbar, index, registry }: ArrayFieldItemTemplateProps) {
  const { depth } = useContext(Entry);
  const { ArrayFieldItemButtonsTemplate: Buttons } = registry.templates;
  return (
    <div className={s.item}>
      <span className={s.index}>{index + 1}</span>
      <div className={s.itemValue}>
        <Entry.Provider value={{ item: index + 1, depth }}>{children}</Entry.Provider>
      </div>
      {hasToolbar && (
        <div className={s.tools}>
          <Buttons {...buttonsProps} />
        </div>
      )}
    </div>
  );
}

/** One entry of a free-form map: its key on top, its value below. */
function MapEntry({ id, label, children, onKeyRenameBlur, onRemoveProperty, registry, uiSchema }: FieldTemplateProps) {
  const { depth } = useContext(Entry);
  const { RemoveButton } = registry.templates.ButtonTemplates;
  const info = (registry.formContext.keys as KeyInfo[])[depth];
  const unnamed = UNNAMED.test(label);
  return (
    <div className={s.entry}>
      <label className={s.key} htmlFor={`${id}-key`}>
        {info ? t(info.label) : t("键")}
      </label>
      <div className={s.keyRow}>
        <input
          key={label}
          id={`${id}-key`}
          className={unnamed ? s.unnamed : undefined}
          defaultValue={unnamed ? "" : label}
          placeholder={info?.example && `${t("例如")} ${info.example}`}
          onBlur={(e) => e.target.value.trim() && onKeyRenameBlur(e)}
        />
        <RemoveButton onClick={onRemoveProperty} registry={registry} uiSchema={uiSchema} />
      </div>
      {unnamed && <p className={s.error}>{t("还没填写，填好后才会生效")}</p>}
      <div className={s.value}>
        <Entry.Provider value={{ key: label, depth: depth + 1 }}>{children}</Entry.Provider>
      </div>
    </div>
  );
}
