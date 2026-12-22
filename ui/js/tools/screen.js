import { t } from "../i18n.js";
import { tabbed } from "../screen.js";
import { locks } from "./file-locks.js";
import { memory } from "./memory.js";
import { sessions } from "./sessions.js";
import { startup } from "./startup.js";
import { tweaks } from "./tweaks.js";

export const showTools = tabbed(() => t("nav.tools"), {
  startup: { label: () => t("tools.startup"), show: startup },
  memory: { label: () => t("tools.memory"), show: memory },
  tweaks: { label: () => t("tools.tweaks"), show: tweaks },
  locks: { label: () => t("tools.locks"), show: locks },
  sessions: { label: () => t("tools.sessions"), show: sessions },
});
