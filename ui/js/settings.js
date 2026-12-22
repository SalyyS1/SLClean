import { call, env, saveSettings } from "./backend.js";
import { rescan } from "./clean/model.js";
import { h } from "./dom.js";
import { language, setLanguage, t } from "./i18n.js";
import { frame, titleRow } from "./screen.js";
import { applyTheme, themeChoice } from "./theme.js";
import { attempt, button, card, row, section, segmented, toast, toggle } from "./ui.js";

export async function showSettings(stage, go) {
  const page = frame(stage);
  let audit = null;
  let updating = false;

  const save = async (patch) => {
    const before = env.rootsVersion;
    await attempt(saveSettings(patch));
    if (env.rootsVersion !== before) rescan();
    audit = await call("audit_current_settings").catch(() => null);
    paint();
  };

  const folders = (key, about) => {
    const list = env.settings[key] ?? [];
    const missing = new Set(audit?.[key === "extra_roots" ? "missing_extra_roots" : "missing_excluded_roots"] ?? []);
    const add = async () => {
      const p = await attempt(call("pick_folder", { title: t(`set.${key}`) }));
      if (p && !list.includes(p)) save({ [key]: [...list, p] });
    };
    return section(t(`set.${key}`), about, null, card(
      list.map((p) => row({ name: p, sub: missing.has(p) ? t("set.missing") : "", tail: button(t("set.remove"), () => save({ [key]: list.filter((x) => x !== p) }), "small") })),
      row({ name: t(list.length ? "set.addMore" : "set.empty"), kind: "off", tail: button(t("set.add"), add, "small", { "data-key": `add:${key}` }) })));
  };

  const check = async () => {
    updating = true;
    paint();
    env.update = (await attempt(call("check_for_updates"))) ?? env.update;
    updating = false;
    if (env.update && !env.update.update_available) toast(t("set.latest"));
    paint();
  };
  const install = async () => {
    const u = env.update;
    if (!u.setup_url) return attempt(call("open_update_url", { url: u.release_url }));
    updating = true;
    paint();
    await attempt(call("install_update", { url: u.setup_url, version: u.latest_version }));
    updating = false;
    paint();
  };

  const updateRow = () => {
    const u = env.update;
    if (u?.update_available) return row({ name: t("set.newVersion", { v: u.latest_version }), sub: u.notes_preview, tail: button(t(updating ? "set.installing" : "set.install"), install, "small", { disabled: updating }) });
    return row({ name: u ? t("set.version", { v: u.current_version }) : t("set.updates"), tail: button(t(updating ? "set.checking" : "set.check"), check, "small", { disabled: updating, "data-key": "check" }) });
  };

  const budget = h("input", {
    class: "field", type: "number", min: "0", max: "4000", "data-key": "budget", "aria-label": t("set.budget"), vars: { width: "96px" }, value: env.settings.free_space_budget_gb ?? "",
    onchange: (e) => save({ free_space_budget_gb: Number(e.target.value) > 0 ? Math.round(Number(e.target.value)) : null }),
  });

  function paint() {
    const s = env.settings;
    page.head(titleRow(t("nav.settings")));
    page.list(
      section(t("set.look"), "", null, card(
        row({ name: t("set.language"), tail: segmented([["vi", "Tiếng Việt"], ["en", "English"]], language(), async (v) => (setLanguage(v), await save({ language: v }), go("settings")), t("set.language")) }),
        row({ name: t("set.theme"), tail: segmented(["system", "light", "dark"].map((x) => [x, t(`set.${x}`)]), themeChoice(), (v) => (applyTheme(v), paint()), t("set.theme")) }))),
      section(t("set.cleaning"), "", null, card(
        row({ name: t("set.mode"), sub: t(s.to_trash ? "del.trashNote" : "del.directNote"), tail: segmented([["direct", t("del.direct")], ["trash", t("del.trash")]], s.to_trash ? "trash" : "direct", (v) => save({ to_trash: v === "trash" }), t("set.mode")) }),
        row({ name: t("set.budget"), sub: t("set.budgetNote"), tail: budget }))),
      folders("extra_roots", t("set.extraAbout")),
      folders("excluded_roots", t("set.excludedAbout")),
      section(t("set.about"), "", null, card(
        updateRow(),
        row({ name: t("set.autoCheck"), tail: toggle("auto", !s.skip_update_check_on_launch, t("set.autoCheck"), (v) => save({ skip_update_check_on_launch: !v })) }),
        row({ name: "GitHub", sub: "github.com/SalyyS1/SLClean", tail: button(t("set.releases"), () => attempt(call("open_update_url", { url: env.update?.release_url || "https://github.com/SalyyS1/SLClean/releases" })), "small") }))));
  }
  paint();
  audit = await call("audit_current_settings").catch(() => null);
  paint();
}
