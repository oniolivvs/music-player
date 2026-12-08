import test from "node:test";
import assert from "node:assert/strict";
import { readdir, readFile } from "node:fs/promises";
import path from "node:path";

const ROOT = new URL("..", import.meta.url);
const VIEWS_DIR = new URL("../native/src/views/", import.meta.url);
const WIDGETS_PATH = new URL("../native/src/widgets.rs", import.meta.url);

/**
 * Automatic Icon Alignment Rule Guard:
 * Every icon rendered in `native/src/views/*.rs` MUST go through the optical centering
 * primitives in `widgets.rs` (`paint_icon_centered`, `paint_icon_box`, or widgets backed
 * by them such as `nav_item`, `btn*`, `icon_btn`, `seg_pill`, `menu_item`, `menu_sub`).
 * Raw `theme::icon_font(...)`, `widgets::icon(...)`, or direct `painter().text(..., icon::`
 * calls are banned because raw font line boxes misalign icons relative to adjacent labels.
 */
test("all native views use automatic optical icon alignment helpers", async () => {
  const entries = await readdir(VIEWS_DIR);
  const violations = [];
  for (const name of entries) {
    if (!name.endsWith(".rs")) continue;
    const text = await readFile(new URL(name, VIEWS_DIR), "utf8");
    const lines = text.split(/\r?\n/);
    lines.forEach((line, idx) => {
      if (line.trimStart().startsWith("//")) return;
      if (/\btheme::icon_font\s*\(/.test(line)) {
        violations.push(`${name}:${idx + 1}: raw theme::icon_font() bypasses optical centering`);
      }
      if (/\bwidgets::icon\s*\(/.test(line)) {
        violations.push(`${name}:${idx + 1}: raw widgets::icon() bypasses optical centering`);
      }
      if (/\.text\s*\([^;]*\bicon::/.test(line)) {
        violations.push(`${name}:${idx + 1}: direct painter.text() with icon:: bypasses paint_icon_centered`);
      }
    });
  }
  assert.deepEqual(
    violations,
    [],
    `Icon alignment rule violations:\n${violations.join("\n")}`
  );
});

test("widgets.rs enforces mesh_bounds icon centering and cap-height text alignment", async () => {
  const widgets = await readFile(WIDGETS_PATH, "utf8");
  assert.match(widgets, /fn icon_galley_pos\(/, "icon_galley_pos helper missing");
  assert.match(widgets, /galley\.mesh_bounds/, "icons must center on galley.mesh_bounds");
  assert.match(widgets, /fn cap_height_mid_y\(/, "cap_height_mid_y optical text alignment helper missing");
  assert.match(widgets, /fn aligned_galley_pos\(/, "aligned_galley_pos helper missing");
  // No raw painter().text(..., theme::icon_font(...)) anywhere in widgets.rs
  assert.doesNotMatch(widgets, /\.text\s*\([^;]*theme::icon_font/);
  assert.ok(path.basename(ROOT.pathname).length > 0);
});
