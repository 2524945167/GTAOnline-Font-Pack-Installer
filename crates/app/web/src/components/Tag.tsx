import type { ReactNode } from "react";
import s from "./Tag.module.css";

export function Tag({ tone = "plain", children }: { tone?: "plain" | "ok" | "info" | "warn" | "bad"; children: ReactNode }) {
  return <span className={`${s.tag} ${s[tone]}`}>{children}</span>;
}
