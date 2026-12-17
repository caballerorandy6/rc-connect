import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { startMonitoring } from "./monitoring";
import "./styles.css";

void startMonitoring();

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
