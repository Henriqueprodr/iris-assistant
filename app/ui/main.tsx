import { StrictMode, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import "./styles.css";
import Widget from "./widget/Widget";
import SettingsWindow from "./settings/Settings";
import Overlay from "./overlay/Overlay";
import MenuPopover from "./menu/MenuPopover";

function route() {
  return window.location.hash.replace(/^#/, "").split("?")[0] || "/control";
}

function App() {
  const [r, setR] = useState(route());
  useEffect(() => {
    const on = () => setR(route());
    window.addEventListener("hashchange", on);
    return () => window.removeEventListener("hashchange", on);
  }, []);
  if (r.startsWith("/chat")) return <Widget />;
  if (r.startsWith("/settings")) return <SettingsWindow />;
  if (r.startsWith("/overlay")) return <Overlay />;
  if (r.startsWith("/menu")) return <MenuPopover />;
  // the old pill window is a hidden anchor now (see windows.rs)
  return null;
}

const mount = () =>
  createRoot(document.getElementById("root")!).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );

if (import.meta.env.DEV && new URLSearchParams(location.search).has("preview")) {
  import("./preview").then(mount);
} else {
  mount();
}
