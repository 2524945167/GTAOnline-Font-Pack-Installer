import * as Radix from "@radix-ui/react-dialog";
import type { ReactNode } from "react";
import s from "./Dialog.module.css";

interface Props {
  open: boolean;
  onClose?: () => void;
  icon?: ReactNode;
  title: ReactNode;
  subtitle?: ReactNode;
  children?: ReactNode;
  actions?: ReactNode;
  width?: number;
}

/** Modal sheet. Without `onClose` it can only be left through its own actions (running jobs). */
export function Dialog({ open, onClose, icon, title, subtitle, children, actions, width = 460 }: Props) {
  return (
    <Radix.Root open={open} onOpenChange={(o) => !o && onClose?.()}>
      <Radix.Portal>
        <Radix.Overlay className={s.overlay} />
        <Radix.Content
          className={s.content}
          style={{ width }}
          onEscapeKeyDown={(e) => !onClose && e.preventDefault()}
          onPointerDownOutside={(e) => !onClose && e.preventDefault()}
          aria-describedby={undefined}
        >
          <header className={s.head}>
            {icon && <span className={s.icon}>{icon}</span>}
            <div>
              <Radix.Title className={s.title}>{title}</Radix.Title>
              {subtitle && <p className={s.subtitle}>{subtitle}</p>}
            </div>
          </header>
          {children && <div className={s.body}>{children}</div>}
          {actions && <footer className={s.actions}>{actions}</footer>}
        </Radix.Content>
      </Radix.Portal>
    </Radix.Root>
  );
}
