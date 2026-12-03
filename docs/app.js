import init, { start, start_with_font, select_view, set_dark_theme } from "./pkg/sagui_wasm_demo.js";
import { CATALOG } from "./catalog-data.js";

const RUST_KEYWORDS = new Set([
  "let", "mut", "fn", "pub", "use", "struct", "enum", "impl", "trait", "for",
  "in", "if", "else", "match", "move", "return", "true", "false", "const", "mod"
]);

function escapeHtml(str) {
  return str.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
}

function highlightRust(code) {
  const tokenRe = /(\/\/[^\n]*)|("(?:\\.|[^"\\])*")|('(?:\\.|[^'\\])')|(\b[a-z_][a-zA-Z0-9_]*!)|(\b[A-Z][a-zA-Z0-9_]*\b)|(\b\d+(?:\.\d+)?(?:usize|i32|u32|f64)?\b)|(\b[a-z_][a-zA-Z0-9_]*\b)(?=\s*\()|(\b[a-z_][a-zA-Z0-9_]*\b)/g;
  let out = "";
  let last = 0;
  for (const m of code.matchAll(tokenRe)) {
    out += escapeHtml(code.slice(last, m.index));
    const [full, cmt, str, ch, mac, ty, num, fnCall, ident] = m;
    if (cmt) out += `<span class="tok-cmt">${escapeHtml(cmt)}</span>`;
    else if (str) out += `<span class="tok-str">${escapeHtml(str)}</span>`;
    else if (ch) out += `<span class="tok-str">${escapeHtml(ch)}</span>`;
    else if (mac) out += `<span class="tok-mac">${escapeHtml(mac)}</span>`;
    else if (ty) out += `<span class="tok-ty">${escapeHtml(ty)}</span>`;
    else if (num) out += `<span class="tok-num">${escapeHtml(num)}</span>`;
    else if (fnCall) {
      out += RUST_KEYWORDS.has(fnCall)
        ? `<span class="tok-kw">${escapeHtml(fnCall)}</span>`
        : `<span class="tok-fn">${escapeHtml(fnCall)}</span>`;
    } else if (ident) {
      out += RUST_KEYWORDS.has(ident)
        ? `<span class="tok-kw">${escapeHtml(ident)}</span>`
        : escapeHtml(ident);
    } else {
      out += escapeHtml(full);
    }
    last = m.index + full.length;
  }
  out += escapeHtml(code.slice(last));
  return out;
}

let wasmReady = false;
let currentComp = CATALOG[0];
let currentVariantIdx = 0;
let canvasDark = true;

const navEl = document.getElementById("catalog-nav");
const searchEl = document.getElementById("catalog-search");
const stageNameEl = document.getElementById("stage-name");
const stageCatEl = document.getElementById("stage-cat");
const stageDescEl = document.getElementById("stage-desc");
const variantPillsEl = document.getElementById("variant-pills");
const stageCodeEl = document.getElementById("stage-code");
const copyBtnEl = document.getElementById("copy-snippet-btn");
const wasmStatusEl = document.getElementById("wasm-status");
const canvasLightBtn = document.getElementById("canvas-light-btn");
const canvasDarkBtn = document.getElementById("canvas-dark-btn");
const docsThemeBtn = document.getElementById("docs-theme-btn");
const saguiRootEl = document.getElementById("sagui-root");
const navFullDemoLink = document.getElementById("nav-full-demo-link");

if (navFullDemoLink) {
  navFullDemoLink.addEventListener("click", () => {
    const demo = CATALOG.find((c) => c.id === "full-app-demo");
    if (demo) selectComponent(demo, 0);
  });
}

function renderSidebar(filter = "") {
  const q = filter.trim().toLowerCase();
  const grouped = new Map();
  for (const item of CATALOG) {
    if (
      q &&
      !item.name.toLowerCase().includes(q) &&
      !item.category.toLowerCase().includes(q) &&
      !item.description.toLowerCase().includes(q)
    ) {
      continue;
    }
    if (!grouped.has(item.category)) grouped.set(item.category, []);
    grouped.get(item.category).push(item);
  }

  navEl.innerHTML = "";
  for (const [cat, items] of grouped) {
    const group = document.createElement("div");
    group.className = "nav-section";
    const title = document.createElement("div");
    title.className = "nav-heading";
    title.textContent = cat;
    group.appendChild(title);

    for (const item of items) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "nav-btn" + (item.id === currentComp.id ? " active" : "");
      btn.innerHTML = `<span>${escapeHtml(item.name)}</span>` +
        (item.variants.length > 1 ? `<span class="nav-count">${item.variants.length}</span>` : "");
      btn.addEventListener("click", () => {
        selectComponent(item, 0);
        document.getElementById("components").scrollIntoView({ behavior: "smooth", block: "start" });
      });
      group.appendChild(btn);
    }
    navEl.appendChild(group);
  }
}

function selectComponent(comp, variantIdx = 0) {
  currentComp = comp;
  currentVariantIdx = Math.min(variantIdx, comp.variants.length - 1);
  const variant = comp.variants[currentVariantIdx];

  stageNameEl.textContent = comp.name;
  stageCatEl.textContent = comp.category;
  stageDescEl.textContent = comp.description;
  stageCodeEl.innerHTML = highlightRust(variant.code);

  variantPillsEl.innerHTML = "";
  if (comp.variants.length > 1) {
    const lbl = document.createElement("span");
    lbl.className = "tab-label";
    lbl.textContent = "variant";
    variantPillsEl.appendChild(lbl);

    comp.variants.forEach((v, idx) => {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "seg-btn" + (idx === currentVariantIdx ? " active" : "");
      btn.textContent = v.label;
      btn.addEventListener("click", () => selectComponent(comp, idx));
      variantPillsEl.appendChild(btn);
    });
  } else {
    const lbl = document.createElement("span");
    lbl.className = "tab-label";
    lbl.textContent = "interactive preview";
    variantPillsEl.appendChild(lbl);
  }

  renderSidebar(searchEl.value);

  if (saguiRootEl) {
    saguiRootEl.classList.toggle("expanded", Boolean(comp.expanded));
  }

  if (wasmReady) {
    select_view(variant.slot);
  }
}

copyBtnEl.addEventListener("click", async () => {
  const code = currentComp.variants[currentVariantIdx].code;
  try {
    await navigator.clipboard.writeText(code);
    copyBtnEl.textContent = "Copied";
    setTimeout(() => (copyBtnEl.textContent = "Copy"), 1200);
  } catch {
    copyBtnEl.textContent = "Failed";
  }
});

searchEl.addEventListener("input", () => renderSidebar(searchEl.value));

function setCanvasTheme(dark) {
  canvasDark = dark;
  canvasLightBtn.classList.toggle("active", !dark);
  canvasDarkBtn.classList.toggle("active", dark);
  if (wasmReady) {
    set_dark_theme(dark);
  }
}
canvasLightBtn.addEventListener("click", () => setCanvasTheme(false));
canvasDarkBtn.addEventListener("click", () => setCanvasTheme(true));

docsThemeBtn.addEventListener("click", () => {
  const root = document.documentElement;
  const next = root.getAttribute("data-theme") === "dark" ? "light" : "dark";
  root.setAttribute("data-theme", next);
  docsThemeBtn.textContent = next === "dark" ? "Light" : "Dark";
  setCanvasTheme(next === "dark");
});

document.getElementById("qs-cargo").innerHTML = highlightRust(`[dependencies]
sagui = { git = "https://github.com/Levyks/sagui", features = ["gdi"] }
# Minimal Windows binary (~799 KiB measured 2026-12, without UIA a11y / OS dialogs):
# sagui = { git = "https://github.com/Levyks/sagui", default-features = false, features = ["winit", "gdi"] }`);

document.getElementById("qs-main").innerHTML = highlightRust(`use sagui::prelude::*;

fn main() {
    let count = RwSignal::new(0);

    App::new()
        .title("sagui — Counter")
        .size(360.0, 180.0)
        .run(move || {
            vstack((
                label(move || format!("Count: {}", count.get())).font_size(22.0).bold(),
                hstack((
                    button("-1").on_click(move |_| count.update(|c| *c -= 1)),
                    button("+1").on_click(move |_| count.update(|c| *c += 1)),
                ))
                .spacing(10.0),
            ))
            .spacing(14.0)
            .padding(Insets::uniform(24.0))
        });
}`);

async function bootWasm() {
  try {
    await init();
    try {
      const res = await fetch("./font.ttf");
      if (res.ok) {
        const buf = new Uint8Array(await res.arrayBuffer());
        start_with_font(buf);
      } else {
        start();
      }
    } catch {
      start();
    }
    wasmReady = true;
    select_view(currentComp.variants[currentVariantIdx].slot);
    set_dark_theme(canvasDark);
    wasmStatusEl.textContent = "wasm32 • sagui-sw (tiny-skia + swash) • interactive";
  } catch (err) {
    wasmStatusEl.textContent = `wasm failed: ${err}`;
    console.error(err);
  }
}

selectComponent(CATALOG[0], 0);
bootWasm();
