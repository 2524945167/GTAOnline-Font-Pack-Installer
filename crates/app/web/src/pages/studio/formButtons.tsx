import type { IconButtonProps } from "@rjsf/utils";
import { ArrowDown, ArrowUp, Copy, Plus, X } from "lucide-react";
import type { ComponentType } from "react";
import { t } from "../../i18n";
import s from "./OpForm.module.css";

// rjsf's default buttons draw Bootstrap glyph icons, which this app does not load.
function icon(Icon: ComponentType<{ size?: number }>, label: string, wide = false) {
  return function IconButton({ icon: _i, iconType: _t, uiSchema: _u, registry: _r, className: _c, ...props }: IconButtonProps) {
    return (
      <button type="button" className={wide ? s.add : s.icon} data-tip={wide ? undefined : t(label)} aria-label={t(label)} {...props}>
        <Icon size={14} />
        {wide && t(label)}
      </button>
    );
  };
}

export const buttonTemplates = {
  AddButton: icon(Plus, "添加", true),
  CopyButton: icon(Copy, "复制"),
  MoveUpButton: icon(ArrowUp, "上移"),
  MoveDownButton: icon(ArrowDown, "下移"),
  RemoveButton: icon(X, "删除"),
  ClearButton: icon(X, "清空"),
};
