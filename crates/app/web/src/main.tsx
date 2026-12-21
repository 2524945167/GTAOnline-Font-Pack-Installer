import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { connect } from "./state/store";
import { applyTheme, initialTheme } from "./theme/useTheme";
import { actLikeApp } from "./theme/actLikeApp";
import "./theme/tokens.css";
import "./theme/base.css";

applyTheme(initialTheme());
actLikeApp();
connect();
createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
