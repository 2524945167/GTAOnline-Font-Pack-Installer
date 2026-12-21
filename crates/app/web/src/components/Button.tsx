import type { ButtonHTMLAttributes } from "react";
import s from "./Button.module.css";

type Props = ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: "default" | "primary" | "ghost" | "danger";
  size?: "sm" | "md";
  /** Names a button that shows only an icon. */
  tip?: string;
};

export function Button({ variant = "default", size = "md", tip, className, ...rest }: Props) {
  return <button type="button" data-tip={tip} aria-label={tip} className={`${s.btn} ${s[variant]} ${s[size]} ${className ?? ""}`} {...rest} />;
}
