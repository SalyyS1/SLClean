import { call, env } from "./backend.js";
import { h, icon } from "./dom.js";
import { setLanguage, t } from "./i18n.js";
import { applyTheme, isDark, onThemeChange } from "./theme.js";
import * as clean from "./clean/screen.js";
import { showStorage } from "./storage/screen.js";
import { showApps } from "./apps/screen.js";
import { showTools } from "./tools/screen.js";
import { showLog } from "./log.js";
import { showSettings } from "./settings.js";

const SCREENS = { clean: clean.show, storage: showStorage, apps: showApps, tools: showTools, log: showLog, settings: showSettings };
const stage = document.getElementById("stage");
const side = document.getElementById("side");
let current = "clean";

function navButton(id) {
  return h("button", { type: "button", class: "nav", "data-screen": id, "aria-current": id === current ? "page" : undefined, onclick: () => go(id) },
    icon(id), t(`nav.${id}`), id === "settings" && env.update?.update_available && h("span", { class: "dot", title: t("set.updateReady") }));
}

function themeButton() {
  const label = t(isDark() ? "nav.toLight" : "nav.toDark");
  return h("button", { type: "button", class: "theme", "data-key": "theme", title: label, "aria-label": label, onclick: () => applyTheme(isDark() ? "light" : "dark") }, icon(isDark() ? "sun" : "moon", 17));
}

function paintSide() {
  side.setAttribute("aria-label", t("nav.label"));
  side.replaceChildren(
    h("div", { class: "brand" }, h("img", { src: "brand/app-icon-128.png", alt: "" }), "SLClean", themeButton()),
    ...["clean", "storage", "apps", "tools"].map(navButton),
    h("div", { class: "gap" }),
    ...["log", "settings"].map(navButton));
}

export function go(id) {
  current = id;
  paintSide();
  SCREENS[id](stage, go);
}

onThemeChange(() => {
  const focused = document.activeElement?.dataset?.key === "theme";
  paintSide();
  if (focused) side.querySelector(".theme").focus();
  if (current === "settings") showSettings(stage, go);
});

async function boot() {
  applyTheme();
  const [lang, settings, elevated] = await Promise.all([call("ui_language"), call("get_settings"), call("is_elevated")]);
  setLanguage(lang);
  Object.assign(env, { settings, elevated });
  go("clean");
  clean.start();
  if (!settings.skip_update_check_on_launch) {
    env.update = await call("check_for_updates").catch(() => null);
    if (env.update?.update_available) paintSide();
  }
}

boot();
