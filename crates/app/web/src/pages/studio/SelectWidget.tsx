import { enumOptionSelectedValue, enumOptionValueDecoder, enumOptionValueEncoder, getOptionValueFormat, SelectedOptionDescription, type WidgetProps } from "@rjsf/utils";
import { Select } from "../../components/Select";
import { t } from "../../i18n";

/** rjsf's select, drawn with the app's own drop-down list. */
export function SelectWidget({ id, schema, value, options, required, disabled, readonly, registry, uiSchema, onChange }: WidgetProps) {
  const { enumOptions = [], enumDisabled, emptyValue } = options;
  const format = getOptionValueFormat(options);
  const items = enumOptions.map((o, i) => ({
    value: enumOptionValueEncoder(o.value, i, format),
    label: o.label,
    disabled: enumDisabled?.includes(o.value),
  }));
  const optional = !required && schema.default === undefined;
  return (
    <>
      <SelectedOptionDescription id={id} options={options} registry={registry} uiSchema={uiSchema} value={value} multiple={false} />
      <Select
        id={id}
        value={String(enumOptionSelectedValue(value, enumOptions, false, format, ""))}
        options={optional ? [{ value: "", label: t("不设置") }, ...items] : items}
        placeholder={t("选择…")}
        disabled={disabled || readonly}
        onChange={(v) => onChange(enumOptionValueDecoder(v, enumOptions, format, emptyValue))}
      />
    </>
  );
}
