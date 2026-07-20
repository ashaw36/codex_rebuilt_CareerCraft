import "./shared/styles/tokens.css";
import "./shared/styles/app.css";
import { App } from "./app";
const root = document.querySelector<HTMLElement>("#app");
if (!root) throw new Error("应用挂载节点不存在");
new App(root).mount();
