import { t } from "../i18n.js";
import { tabbed } from "../screen.js";
import { bigFiles, folders } from "./disk-scan.js";
import { duplicates } from "./duplicates.js";

export const showStorage = tabbed(() => t("nav.storage"), {
  folders: { label: () => t("storage.folders"), show: folders },
  files: { label: () => t("storage.files"), show: bigFiles },
  dupes: { label: () => t("storage.dupes"), show: duplicates },
});
