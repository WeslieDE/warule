import React from "react";
import ReactDOM from "react-dom/client";
import { MotionConfig } from "framer-motion";
import App from "./App";
import { AppProvider } from "./lib/store";
import ErrorBoundary from "./components/ErrorBoundary";
import "./index.css";
import { initLang } from "./lib/i18n";

initLang();

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <MotionConfig reducedMotion="user">
      <ErrorBoundary onBack={() => location.reload()}>
        <AppProvider>
          <App />
        </AppProvider>
      </ErrorBoundary>
    </MotionConfig>
  </React.StrictMode>,
);
