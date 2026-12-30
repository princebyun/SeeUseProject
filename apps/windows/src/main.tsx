import React from "react";
import ReactDOM from "react-dom/client";
import { App } from "./App";
import { ErrorBoundary } from "./components/ErrorBoundary";
import { toErrorMessage } from "./core/errors";
import { reportUiError } from "./services/tauriBridge";
import "./index.css";

window.addEventListener("error", (event) => reportUiError(event.message));
window.addEventListener("unhandledrejection", (event) =>
  reportUiError(toErrorMessage(event.reason)),
);

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <ErrorBoundary>
      <App />
    </ErrorBoundary>
  </React.StrictMode>,
);
