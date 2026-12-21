import { useEffect, useState } from "react";
import { api } from "../../api/commands";
import { useStore } from "../../state/store";
import type { HandlingCatalog } from "./model";
import type { StatKind } from "./wording";

const loaded: Partial<Record<StatKind, HandlingCatalog>> = {};

export function useHandlingCatalog(kind: StatKind): HandlingCatalog | undefined {
  const [catalog, setCatalog] = useState(loaded[kind]);
  useEffect(() => {
    if (loaded[kind]) return;
    api[kind]().then(
      (res) => {
        loaded[kind] = res as HandlingCatalog;
        setCatalog(loaded[kind]);
      },
      (e: Error) => useStore.getState().notify(e.message),
    );
  }, [kind]);
  return catalog;
}
