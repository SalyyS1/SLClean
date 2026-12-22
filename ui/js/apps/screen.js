import { t } from "../i18n.js";
import { tabbed } from "../screen.js";
import { installed } from "./installed.js";
import { leftovers } from "./leftovers.js";
import { upgrades } from "./upgrades.js";

export const showApps = tabbed(() => t("nav.apps"), {
  installed: { label: () => t("apps.installed"), show: installed },
  leftovers: { label: () => t("apps.leftovers"), show: leftovers },
  upgrades: { label: () => t("apps.upgrades"), show: upgrades },
});
