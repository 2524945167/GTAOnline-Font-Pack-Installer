import { CircleAlert, CircleCheck } from "lucide-react";
import { useEffect, useState } from "react";
import { useStore } from "../state/store";
import s from "./Toast.module.css";

export function Toast() {
  const toast = useStore((x) => x.toast);
  const [shown, setShown] = useState(false);
  useEffect(() => {
    if (!toast) return;
    setShown(true);
    const timer = setTimeout(() => setShown(false), 4200);
    return () => clearTimeout(timer);
  }, [toast]);
  if (!toast) return null;
  return (
    <div className={`${s.toast} ${shown ? s.open : ""}`} role="status">
      {toast.ok ? <CircleCheck className={s.ok} /> : <CircleAlert className={s.warn} />}
      <span>{toast.text}</span>
    </div>
  );
}
