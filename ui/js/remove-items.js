// Xoá các file/thư mục người dùng đã tick ngoài màn Dọn dẹp (file lớn, bản trùng, đồ còn sót).
// Đây là dữ liệu không tự tạo lại được, nên mặc định đưa vào Thùng rác.
import { call } from "./backend.js";
import { confirmDelete } from "./dialog.js";
import { size, tidyPath } from "./format.js";
import { t } from "./i18n.js";
import { attempt, toast } from "./ui.js";

/** items: [{id, path, bytes}]. Trả tập id đã xoá xong. */
export async function removeItems(items) {
  const total = items.reduce((s, i) => s + i.bytes, 0);
  const answer = await confirmDelete({
    title: t("del.title", { n: items.length, size: size(total) }),
    list: items.map((i) => [tidyPath(i.path), size(i.bytes)]),
    action: t("del.action"),
    toTrash: true,
  });
  if (!answer) return new Set();
  const requests = items.map((i) => ({ id: i.id, paths: [i.path], keep_root: false }));
  const results = (await attempt(call("clean", { items: requests, toTrash: answer.toTrash }))) ?? [];
  const excluded = results.filter((r) => r.error === "excluded").length;
  const failed = results.filter((r) => r.skipped > 0 || (r.error && r.error !== "excluded"));
  const freed = size(results.reduce((s, r) => s + r.freed, 0));
  if (excluded) toast(t("del.excluded", { n: excluded }));
  else toast(failed.length ? t("del.partial", { size: freed, n: failed.length }) : t(answer.toTrash ? "del.trashed" : "del.done", { size: freed }));
  return new Set(results.filter((r) => !r.error || r.error === "missing").map((r) => r.id));
}
