import Form from "@rjsf/core";
import { englishStringTranslator, type RJSFSchema, TranslatableString } from "@rjsf/utils";
import validator from "@rjsf/validator-ajv8";
import { useMemo, useState } from "react";
import { t } from "../../i18n";
import { ListOrColor } from "./ColorField";
import { buttonTemplates } from "./formButtons";
import { Field, FieldTitle, keyInfo, ListItem } from "./formKeys";
import { SelectWidget } from "./SelectWidget";
import s from "./OpForm.module.css";

const templates = { ButtonTemplates: buttonTemplates, FieldTemplate: Field, TitleFieldTemplate: FieldTitle, ArrayFieldItemTemplate: ListItem };
/** Optional fixed-size lists stay unset; rjsf would otherwise fill them with empty items, which the backend rejects. */
const defaults = { arrayMinItems: { populate: "requiredOnly" } } as const;
const fields = { ArrayField: ListOrColor };
const widgets = { SelectWidget };
const ui = { "ui:submitButtonOptions": { norender: true } };

/** New text entries start empty instead of holding rjsf's "New Value". */
const translateString: typeof englishStringTranslator = (key, params) => (key === TranslatableString.NewStringDefault ? "" : englishStringTranslator(key, params));

/** The catalog writes titles and descriptions in Chinese; a property may itself be called `title`, hence the type check. */
const translated = (schema: RJSFSchema): RJSFSchema =>
  JSON.parse(JSON.stringify(schema), (key, v) => {
    if ((key === "title" || key === "description") && typeof v === "string") return t(v);
    // An optional structure is "itself or null"; without titles rjsf calls the two "Option 1" and "Option 2".
    if (key === "anyOf") return v.map((o: RJSFSchema) => ({ title: t(o.type === "null" ? "不设置" : "设置以下内容"), ...o }));
    return v;
  });

/** Form generated from an operation's JSON Schema, or the raw JSON when `raw` is set. */
export function OpForm({ schema, value, raw, onChange }: { schema: RJSFSchema; value: unknown; raw: boolean; onChange(v: unknown): void }) {
  const [text, setText] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const formContext = useMemo(() => ({ keys: keyInfo(schema) }), [schema]);
  // The card header already names and describes the operation; `examples` would bring up the browser's suggestion list.
  const bare = useMemo(() => ({ ...translated(schema), title: undefined, description: undefined, examples: undefined }), [schema]);
  if (raw)
    return (
      <div>
        <textarea
          className={s.json}
          rows={Math.min(24, Math.max(6, (text ?? JSON.stringify(value, null, 2)).split("\n").length))}
          value={text ?? JSON.stringify(value, null, 2)}
          onChange={(e) => {
            setText(e.target.value);
            try {
              onChange(JSON.parse(e.target.value));
              setError(null);
            } catch (err) {
              setError((err as Error).message);
            }
          }}
          onBlur={() => !error && setText(null)}
        />
        {error && <div className={s.error}>{error}</div>}
      </div>
    );
  return (
    <div className={s.form}>
      <Form
        schema={bare}
        translateString={translateString}
        formData={value}
        formContext={formContext}
        validator={validator}
        uiSchema={ui}
        onChange={(e) => onChange(e.formData)}
        showErrorList={false}
        templates={templates}
        fields={fields}
        widgets={widgets}
        noHtml5Validate
        experimental_defaultFormStateBehavior={defaults}
      />
    </div>
  );
}
