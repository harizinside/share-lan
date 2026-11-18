import html
import json
import os

from . import i18n
from .mounts import Denied, Missing, can_upload_here, resolve
from .preview import HAVE_GROUPDOCS
from .state import ST
from .thumb import HAVE_PDF, HAVE_PIL

CSS = r"""
*{box-sizing:border-box}
:root{
  --bg:#f4f6fb; --blob1:#c9c2ff; --blob2:#9ad9ff;
  --card:rgba(255,255,255,.72); --card2:rgba(255,255,255,.55);
  --line:rgba(16,20,45,.10); --line2:rgba(16,20,45,.06);
  --text:#12142099; --ink:#121420; --muted:#5b6076;
  --accent:#5a48f5; --accent2:#9b4bff; --ok:#16a34a; --warn:#c2740a;
  --shadow:0 1px 2px rgba(16,20,45,.06),0 8px 24px rgba(16,20,45,.08);
  --r:14px;
}
@media (prefers-color-scheme:dark){
  :root:not([data-theme=light]){
    --bg:#0a0c12; --blob1:#3a2f7a; --blob2:#123a52;
    --card:rgba(255,255,255,.045); --card2:rgba(255,255,255,.03);
    --line:rgba(255,255,255,.10); --line2:rgba(255,255,255,.06);
    --ink:#e9ebf5; --muted:#8f95ad;
    --accent:#8b7bff; --accent2:#c07bff; --ok:#4ade80; --warn:#fbbf24;
    --shadow:0 1px 2px rgba(0,0,0,.4),0 12px 32px rgba(0,0,0,.35);
  }
}
:root[data-theme=dark]{
  --bg:#0a0c12; --blob1:#3a2f7a; --blob2:#123a52;
  --card:rgba(255,255,255,.045); --card2:rgba(255,255,255,.03);
  --line:rgba(255,255,255,.10); --line2:rgba(255,255,255,.06);
  --ink:#e9ebf5; --muted:#8f95ad;
  --accent:#8b7bff; --accent2:#c07bff; --ok:#4ade80; --warn:#fbbf24;
  --shadow:0 1px 2px rgba(0,0,0,.4),0 12px 32px rgba(0,0,0,.35);
}
html,body{margin:0;height:100%}
body{
  background:var(--bg); color:var(--ink); font:14px/1.5 -apple-system,BlinkMacSystemFont,
  "Segoe UI",Inter,Roboto,sans-serif; -webkit-font-smoothing:antialiased;
}
.bgfx{position:fixed;inset:0;z-index:-1;pointer-events:none;
  background:
    radial-gradient(60vw 50vh at 8% -8%, var(--blob1) 0%, transparent 62%),
    radial-gradient(52vw 44vh at 96% 6%, var(--blob2) 0%, transparent 60%);
  opacity:.5; filter:blur(8px)}
button,input{font:inherit;color:inherit}
button{cursor:pointer;border:0;background:none}
a{color:inherit;text-decoration:none}
.mono{font-variant-numeric:tabular-nums}

/* header */
.top{position:sticky;top:0;z-index:30;display:flex;align-items:center;gap:10px;
  padding:12px 18px;backdrop-filter:blur(14px);
  background:linear-gradient(var(--bg),color-mix(in srgb,var(--bg) 70%,transparent));
  border-bottom:1px solid var(--line2)}
.brand{display:flex;align-items:center;gap:9px;font-weight:650;letter-spacing:-.02em}
.brand svg{width:26px;height:26px}
.brand b{color:var(--accent)}
.spacer{flex:1}
.chip{display:inline-flex;align-items:center;gap:8px;height:36px;padding:0 12px;
  border-radius:999px;border:1px solid var(--line);background:var(--card);
  font-weight:600;letter-spacing:.14em;box-shadow:var(--shadow)}
.chip small{letter-spacing:0;font-weight:500;color:var(--muted)}
.iconbtn{display:grid;place-items:center;width:36px;height:36px;border-radius:11px;
  border:1px solid var(--line);background:var(--card);box-shadow:var(--shadow);
  transition:transform .15s,border-color .15s}
.iconbtn:hover{transform:translateY(-1px);border-color:var(--accent)}
.iconbtn:active{transform:translateY(0) scale(.96)}
.iconbtn svg{width:17px;height:17px;stroke:currentColor;fill:none;stroke-width:1.7;
  stroke-linecap:round;stroke-linejoin:round}
.iconbtn.txt{font-size:11.5px;font-weight:700;letter-spacing:.02em}

main{max-width:1080px;margin:0 auto;
  padding:20px 18px calc(var(--upload-space, 24px) + env(safe-area-inset-bottom))}

/* toolbar */
.bar{display:flex;align-items:center;gap:12px;flex-wrap:wrap;margin-bottom:14px}
.crumbs{display:flex;align-items:center;gap:4px;flex:1;min-width:0;flex-wrap:wrap}
.crumbs button{padding:5px 9px;border-radius:9px;color:var(--muted);font-weight:550}
.crumbs button:hover{background:var(--card);color:var(--ink)}
.crumbs .cur{color:var(--ink);font-weight:650;font-size:16px;letter-spacing:-.01em}
.crumbs .sep{color:var(--muted);opacity:.5}
.search{display:flex;align-items:center;gap:7px;height:36px;padding:0 12px;
  border-radius:11px;border:1px solid var(--line);background:var(--card);min-width:180px}
.search svg{width:15px;height:15px;stroke:var(--muted);fill:none;stroke-width:1.8}
.search input{border:0;background:none;outline:none;width:100%}
.tools{display:flex;gap:8px}

/* folder actions */
.actions{display:flex;gap:8px;flex-wrap:wrap;margin-bottom:14px}
.btn{display:inline-flex;align-items:center;gap:7px;height:36px;padding:0 14px;
  border-radius:11px;border:1px solid var(--line);background:var(--card);
  font-weight:600;box-shadow:var(--shadow);transition:transform .15s,border-color .15s}
.btn:hover{transform:translateY(-1px);border-color:var(--accent)}
.btn:active{transform:translateY(0) scale(.98)}
.btn svg{width:15px;height:15px;stroke:currentColor;fill:none;stroke-width:1.8;
  stroke-linecap:round;stroke-linejoin:round}
.btn.primary{background:linear-gradient(135deg,var(--accent),var(--accent2));
  color:#fff;border-color:transparent}
.note{display:inline-flex;align-items:center;gap:6px;padding:0 10px;height:36px;
  border-radius:11px;color:var(--warn);font-size:12.5px;font-weight:550;
  background:color-mix(in srgb,var(--warn) 12%,transparent)}

/* list */
.list{display:flex;flex-direction:column;gap:6px}
.lhead{display:grid;grid-template-columns:28px 42px minmax(0,1fr) 110px 90px 96px auto;
  align-items:center;gap:12px;padding:0 12px;height:30px;color:var(--muted);
  font-size:11.5px;font-weight:600;letter-spacing:.02em;user-select:none}
.lhead .col{display:flex;align-items:center;gap:4px;min-width:0;cursor:pointer;
  padding:0;border:0;background:none;color:inherit;font:inherit;letter-spacing:inherit}
.lhead .col:hover{color:var(--ink)}
.lhead .col.m{justify-content:flex-end;text-align:right}
.lhead .col.m .arrow{order:-1}
.lhead .col .arrow{font-size:9px;line-height:1;opacity:0}
.lhead .col[data-active="1"]{color:var(--accent)}
.lhead .col[data-active="1"] .arrow{opacity:1}
.lhead .ah{justify-self:end}
.row{display:flex;align-items:center;gap:12px;padding:9px 12px;border-radius:var(--r);
  border:1px solid transparent;transition:background .15s,border-color .15s,transform .15s;
  animation:pop .32s backwards}
.row:hover{background:var(--card);border-color:var(--line2)}
.row{display:grid;grid-template-columns:28px 42px minmax(0,1fr) 110px 90px 96px auto;
  align-items:center;gap:12px}
.row .thumb{width:42px;height:42px;border-radius:10px;flex:none;overflow:hidden;
  display:grid;place-items:center;background:var(--card2);border:1px solid var(--line2);
  position:relative}
.tb{position:absolute;inset:0;width:100%;height:100%;object-fit:cover;
  opacity:0;transition:opacity .25s}
.tb.on{opacity:1}
.tb.pdf{object-position:top;background:#fff}
/* video preview on hover (like YouTube) */
.vp{position:absolute;inset:0;width:100%;height:100%;object-fit:cover;
  opacity:0;transition:opacity .25s;pointer-events:none;background:#000}
.ph:hover .vp,.thumb:hover .vp{opacity:1}
.ph:hover .tb,.thumb:hover .tb{opacity:0}
.vp.on{opacity:1}
@media (hover:none){.vp{display:none}}
.row .name{min-width:0;font-weight:550;overflow:hidden;text-overflow:ellipsis;
  white-space:nowrap}
.row .meta{color:var(--muted);font-size:12.5px;flex:none}
.row .kind{color:var(--accent);font-size:11.5px;font-weight:600;
  background:color-mix(in srgb,var(--accent) 12%,transparent);
  padding:2px 8px;border-radius:999px}
.row .act{display:flex;gap:4px;justify-content:flex-end}
.ic{width:22px;height:22px;stroke-width:1.6;fill:none;stroke-linecap:round;stroke-linejoin:round}

/* checklist */
.ck{flex:none;width:20px;height:20px;margin:0;accent-color:var(--accent);cursor:pointer}
.row.checked,.card.checked{border-color:var(--accent);
  background:color-mix(in srgb,var(--accent) 9%,transparent)}

/* grid */
.grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(148px,1fr));gap:12px}
.card{border-radius:var(--r);overflow:hidden;border:1px solid var(--line2);
  background:var(--card);box-shadow:var(--shadow);animation:pop .32s backwards;
  transition:transform .18s}
.card:hover{transform:translateY(-3px)}
.card .ph{aspect-ratio:4/3;display:grid;place-items:center;background:var(--card2);
  overflow:hidden;position:relative}
.card .cap{padding:8px 10px;display:flex;align-items:center;gap:6px}
.card .cap span{flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;
  white-space:nowrap;font-size:12.5px;font-weight:550}
.card .cap .kind{font-size:10px;color:var(--accent)}
.card .qr{position:absolute;top:6px;right:6px;width:28px;height:28px;border-radius:8px;
  background:rgba(0,0,0,.45);color:#fff;display:grid;place-items:center;opacity:0;
  transition:opacity .15s;backdrop-filter:blur(4px)}
.card:hover .qr{opacity:1}
@media (hover:none){.card .qr{opacity:1}}

/* selection bar */
.selbar{position:sticky;top:66px;z-index:20;display:flex;align-items:center;gap:10px;
  flex-wrap:wrap;margin-bottom:14px;padding:9px 12px;border-radius:var(--r);
  border:1px solid var(--accent);background:color-mix(in srgb,var(--accent) 10%,var(--card));
  box-shadow:var(--shadow)}
.selbar .cnt{font-weight:650;flex:1;min-width:120px}
.selbar .cnt small{color:var(--muted);font-weight:500;display:block}
.selbar .btn{padding:0 12px;height:34px;font-size:13px}

/* empty state & skeleton */
.empty{text-align:center;padding:64px 20px;color:var(--muted)}
.empty svg{width:44px;height:44px;stroke:currentColor;fill:none;stroke-width:1.2;
  opacity:.5;margin-bottom:10px}
.sk{height:60px;border-radius:var(--r);background:linear-gradient(90deg,
  var(--card2) 25%,var(--card) 37%,var(--card2) 63%);
  background-size:400% 100%;animation:sh 1.3s infinite;margin-bottom:6px}

/* upload */
.ub{position:fixed;left:0;right:0;bottom:0;z-index:25;padding:12px 18px;
  border-top:1px solid var(--line2);backdrop-filter:blur(14px);
  background:color-mix(in srgb,var(--bg) 82%,transparent)}
.ub .inner{max-width:1080px;margin:0 auto;display:flex;align-items:center;gap:12px;
  flex-wrap:wrap}
.ub .hint{color:var(--muted);font-size:13px;flex:1;min-width:140px}
.jobs{max-width:1080px;margin:0 auto 8px;display:flex;flex-direction:column;gap:6px}
.job{display:flex;align-items:center;gap:10px;font-size:12.5px}
.job .nm{flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.job .pb{width:130px;height:6px;border-radius:99px;background:var(--line);overflow:hidden}
.job .pb i{display:block;height:100%;border-radius:99px;
  background:linear-gradient(90deg,var(--accent),var(--accent2));transition:width .2s}
.job .st{color:var(--muted);flex:none;min-width:112px;text-align:right}

/* drag overlay */
.drop{position:fixed;inset:0;z-index:60;display:none;place-items:center;
  background:color-mix(in srgb,var(--bg) 70%,transparent);backdrop-filter:blur(6px)}
.drop.on{display:grid}
.drop div{padding:52px 64px;border-radius:22px;border:2px dashed var(--accent);
  font-size:17px;font-weight:650;background:var(--card);animation:pulse 1.6s infinite}

/* QR modal */
.modal{position:fixed;inset:0;z-index:70;display:none;place-items:center;padding:20px;
  background:rgba(4,6,14,.62);backdrop-filter:blur(10px)}
.modal.on{display:grid;animation:fade .18s}
.sheet{background:#fff;color:#121420;border-radius:22px;padding:22px;max-width:390px;
  width:100%;text-align:center;box-shadow:0 24px 70px rgba(0,0,0,.5);animation:pop .24s}
.sheet h3{margin:0 0 4px;font-size:15px;color:#101220;overflow:hidden;
  text-overflow:ellipsis;white-space:nowrap}
.sheet p{margin:0 0 14px;font-size:12.5px;color:#6b7080}
.sheet .qrbox{background:#fff;border-radius:14px;padding:8px;border:1px solid #eceef5}
.sheet .qrbox svg,.sheet .qrbox img{width:100%;height:auto;display:block}
.sheet .url{margin-top:12px;font-size:11.5px;color:#6b7080;word-break:break-all;
  background:#f5f6fa;border-radius:10px;padding:9px}
.sheet .row2{display:flex;gap:8px;margin-top:12px}
.sheet .row2 button{flex:1;height:38px;border-radius:11px;font-weight:600;
  border:1px solid #e6e8f0;background:#fff;color:#101220}
.sheet .row2 button.primary{background:linear-gradient(135deg,var(--accent),var(--accent2));
  color:#fff;border-color:transparent}

/* document preview modal */
.modal.pv{padding:0}
.pvbox{width:min(1000px,96vw);height:min(88vh,900px);display:flex;flex-direction:column;
  background:var(--bg);color:var(--ink);border-radius:18px;overflow:hidden;
  border:1px solid var(--line);box-shadow:0 24px 70px rgba(0,0,0,.5);animation:pop .22s}
.pvhead{display:flex;align-items:center;gap:10px;padding:10px 14px;
  border-bottom:1px solid var(--line2);background:var(--card)}
.pvhead b{font-size:14px;min-width:0;overflow:hidden;text-overflow:ellipsis;
  white-space:nowrap}
.pvhead small{color:var(--muted);font-size:12px;flex:none}
.pvspring{flex:1}
.pvhead .btn{height:32px;padding:0 12px;font-size:13px}
.pvnav{width:32px;height:32px;border-radius:9px;border:1px solid var(--line);
  background:var(--card);color:var(--ink);display:grid;place-items:center;
  cursor:pointer;flex:none}
.pvnav svg{width:16px;height:16px;fill:none;stroke:currentColor;stroke-width:2;
  stroke-linecap:round;stroke-linejoin:round}
.pvnav:disabled{opacity:.35;cursor:default}
.pvcount{color:var(--muted);font-size:12px;flex:none;min-width:44px;
  text-align:center}
.pvbody{flex:1;min-height:0;background:#fff}
.pvbody iframe{width:100%;height:100%;border:0;display:block}
.pvbody video{width:100%;height:100%;display:block;background:#000;object-fit:contain}
.pvbody [hidden]{display:none}
.card .pv{position:absolute;bottom:6px;left:6px;width:28px;height:28px;border-radius:8px;
  background:rgba(0,0,0,.45);color:#fff;display:grid;place-items:center;opacity:0;
  transition:opacity .15s;backdrop-filter:blur(4px)}
.card .pv svg{width:15px;height:15px;stroke:#fff;fill:none;stroke-width:1.7;
  stroke-linecap:round;stroke-linejoin:round}
.card:hover .pv{opacity:1}
@media (hover:none){.card .pv{opacity:1}}
.pvbox:fullscreen,.pvbox:-webkit-full-screen{width:100vw;height:100vh;border-radius:0}
@media (max-width:560px){.pvbox{width:100vw;height:100vh;border-radius:0}
  .pvhead{padding:8px 10px;gap:8px;flex-wrap:wrap}
  .pvhead b{order:-1;flex:1 1 calc(100% - 44px)}
  .pvhead small,.pvspring{display:none}
  #pvPrev{margin-left:auto}
  .pvnav{width:36px;height:32px}
  .pvcount{min-width:38px}}

/* toast */
.toasts{position:fixed;left:50%;transform:translateX(-50%);bottom:104px;z-index:80;
  display:flex;flex-direction:column;gap:8px;align-items:center}
.toast{padding:9px 15px;border-radius:11px;background:var(--card);
  border:1px solid var(--line);box-shadow:var(--shadow);backdrop-filter:blur(12px);
  font-size:13px;font-weight:550;animation:pop .2s}
.toast.bad{color:var(--warn)}

@keyframes pop{from{opacity:0;transform:translateY(6px) scale(.99)}}
@keyframes fade{from{opacity:0}}
@keyframes sh{from{background-position:100% 0}to{background-position:0 0}}
@keyframes pulse{50%{transform:scale(1.015)}}
@media (prefers-reduced-motion:reduce){*{animation:none!important;transition:none!important}}
@media (max-width:560px){
  main{padding:16px 12px calc(var(--upload-space, 24px) + env(safe-area-inset-bottom))}
  .top{padding:10px 12px}
  .bar{flex-direction:column;align-items:stretch;gap:10px}
  .crumbs{width:100%}
  .tools{width:100%}
  .search{flex:1}
  .lhead{display:none}
  .row{grid-template-columns:28px 42px minmax(0,1fr) auto;gap:10px}
  .row .meta{display:none}
  .row .act{display:none}
  .chip{letter-spacing:.1em;padding:0 10px}
  .job .pb{width:74px}
}
"""

JS = r"""
const CFG = __CFG__;
const STRINGS = __STRINGS__;
let LANG = CFG.lang || "en";
const $ = s => document.querySelector(s);
const enc = encodeURIComponent;
const deep = new URLSearchParams(location.search).get("p");
let S = {path: deep !== null ? deep : CFG.initial, entries: [], total: 0,
         filter: "", view: "auto", loading: false, sel: new Set()};
let sortKey = localStorage.getItem("ls-sort") || "name";
let sortDir = localStorage.getItem("ls-dir") || "asc";

/* ---------- translation ---------- */
function t(key, vars){
  let s = (STRINGS[LANG] && STRINGS[LANG][key]) || (STRINGS.en && STRINGS.en[key]) || key;
  if (vars) for (const k in vars) s = s.split("{" + k + "}").join(vars[k]);
  return s;
}
function applyStatic(){
  document.documentElement.lang = LANG;
  document.querySelectorAll("[data-i18n]").forEach(el => { el.textContent = t(el.dataset.i18n); });
  document.querySelectorAll("[data-i18n-title]").forEach(el => { el.title = t(el.dataset.i18nTitle); });
  document.querySelectorAll("[data-i18n-ph]").forEach(el => { el.placeholder = t(el.dataset.i18nPh); });
  document.querySelectorAll("[data-i18n-aria]").forEach(el => { el.setAttribute("aria-label", t(el.dataset.i18nAria)); });
  const lb = $("#langBtn");
  if (lb) { lb.textContent = LANG.toUpperCase(); lb.hidden = !CFG.langs || CFG.langs.length < 2; }
}
function toggleLang(){
  const langs = CFG.langs && CFG.langs.length ? CFG.langs : ["en"];
  const i = langs.indexOf(LANG);
  LANG = langs[(i + 1) % langs.length];
  localStorage.setItem("ls-lang", LANG);
  document.cookie = "sl_lang=" + LANG + "; path=/; max-age=31536000; SameSite=Lax";
  applyStatic(); render(); syncUpload();
}

/* ---------- icons ---------- */
const P = {
  dir:  '<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>',
  image:'<rect x="3" y="4" width="18" height="16" rx="2"/><circle cx="9" cy="10" r="1.6"/><path d="m4 17 5-5 4 4 3-2 4 4"/>',
  video:'<rect x="3" y="5" width="18" height="14" rx="2"/><path d="m10 9 5 3-5 3z"/>',
  audio:'<path d="M9 18V6l10-2v12"/><circle cx="6.5" cy="18" r="2.5"/><circle cx="16.5" cy="16" r="2.5"/>',
  archive:'<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M3 9h18M12 4v5m-1.5 3h3m-3 3h3"/>',
  doc:  '<path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z"/><path d="M14 3v5h5M9 13h6M9 17h4"/>',
  xls:  '<path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z"/><path d="M14 3v5h5M8 13h8M8 17h8M12 13v4"/>',
  ppt:  '<path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z"/><path d="M14 3v5h5"/><path d="M8.5 16.5v-3m3 3v-5m3 5V9.5"/>',
  sql:  '<ellipse cx="12" cy="5" rx="7" ry="3"/><path d="M5 5v14c0 1.66 3.13 3 7 3s7-1.34 7-3V5"/><path d="M5 12c0 1.66 3.13 3 7 3s7-1.34 7-3"/>',
  code: '<path d="m9 8-5 4 5 4M15 8l5 4-5 4"/>',
  file: '<path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z"/><path d="M14 3v5h5"/>',
};
const TINT = {dir:"var(--accent)", image:"#e8735a", video:"#c07bff", audio:"#3aa6a0",
              archive:"#d99a2b", doc:"#4a8ef0", xls:"#27a844", ppt:"#f47a3c", sql:"#3aa6d6",
              code:"#5bbf6a", file:"var(--muted)"};
const ico = (k, cls) => `<svg class="${cls||'ic'}" viewBox="0 0 24 24" stroke="${TINT[k]||TINT.file}">${P[k]||P.file}</svg>`;
const KIND_KEY = {dir:"kind.dir", image:"kind.image", video:"kind.video", audio:"kind.audio",
              archive:"kind.archive", doc:"kind.doc", xls:"kind.xls", ppt:"kind.ppt",
              sql:"kind.sql", code:"kind.code", file:"kind.file"};
const kindLabel = k => t(KIND_KEY[k] || "kind.file");
const kindTag = e => `<span class="kind">${e.dir?t("kind.dir"):kindLabel(e.kind)}</span>`;
const UI = {
  eye:'<svg viewBox="0 0 24 24"><path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7-10-7-10-7z"/><circle cx="12" cy="12" r="3"/></svg>',
  qr:'<svg viewBox="0 0 24 24"><rect x="3" y="3" width="7" height="7" rx="1"/><rect x="14" y="3" width="7" height="7" rx="1"/><rect x="3" y="14" width="7" height="7" rx="1"/><path d="M14 14h3v3h-3zM19 19h2v2h-2M14 21h1"/></svg>',
  dl:'<svg viewBox="0 0 24 24"><path d="M12 3v12m0 0 4-4m-4 4-4-4M4 19h16"/></svg>',
  zip:'<svg viewBox="0 0 24 24"><path d="M20 7 12 3 4 7v10l8 4 8-4z"/><path d="M12 12v9M4 7l8 5 8-5"/></svg>',
  link:'<svg viewBox="0 0 24 24"><path d="M10 13a5 5 0 0 0 7 0l2-2a5 5 0 0 0-7-7l-1 1"/><path d="M14 11a5 5 0 0 0-7 0l-2 2a5 5 0 0 0 7 7l1-1"/></svg>',
  sun:'<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M2 12h2m16 0h2M4.9 4.9l1.4 1.4m11.4 11.4 1.4 1.4M19.1 4.9l-1.4 1.4M6.3 17.7l-1.4 1.4"/></svg>',
  moon:'<svg viewBox="0 0 24 24"><path d="M21 13A9 9 0 1 1 11 3a7 7 0 0 0 10 10z"/></svg>',
  grid:'<svg viewBox="0 0 24 24"><rect x="3" y="3" width="7" height="7" rx="1.5"/><rect x="14" y="3" width="7" height="7" rx="1.5"/><rect x="3" y="14" width="7" height="7" rx="1.5"/><rect x="14" y="14" width="7" height="7" rx="1.5"/></svg>',
  list:'<svg viewBox="0 0 24 24"><path d="M4 6h16M4 12h16M4 18h16"/></svg>',
  up:'<svg viewBox="0 0 24 24"><path d="M12 20V8m0 0-4 4m4-4 4 4M4 4h16"/></svg>',
  hash:'<svg viewBox="0 0 24 24"><path d="M10 3 8 21M16 3l-2 18M3.5 8.5h17M3 15.5h17"/></svg>',
  box:'<svg viewBox="0 0 24 24"><path d="M20 7 12 3 4 7v10l8 4 8-4z"/><path d="M4 7l8 5 8-5M12 12v9"/></svg>',
};

/* ---------- utils ---------- */
function human(n){ if(n===null||n===undefined) return "";
  const u=["B","KB","MB","GB","TB"]; let i=0; n=Number(n);
  while(n>=1024&&i<u.length-1){n/=1024;i++}
  return (i?n.toFixed(1):n.toFixed(0))+" "+u[i]; }
function when(ts){ const d=new Date(ts*1000), n=new Date();
  const same=d.toDateString()===n.toDateString();
  return same ? d.toLocaleTimeString([], {hour:"2-digit",minute:"2-digit"})
              : d.toLocaleDateString([], {day:"numeric",month:"short",
                  year: d.getFullYear()===n.getFullYear()?undefined:"numeric"}); }
function toast(msg, bad){ const t=document.createElement("div");
  t.className="toast"+(bad?" bad":""); t.textContent=msg; $("#toasts").append(t);
  setTimeout(()=>{t.style.opacity=0; setTimeout(()=>t.remove(),300)}, 2400); }
async function copy(text, msg){ try{ await navigator.clipboard.writeText(text); toast(msg||t("toast.copied")); }
  catch(e){ const a=document.createElement("textarea"); a.value=text; document.body.append(a);
    a.select(); document.execCommand("copy"); a.remove(); toast(msg||t("toast.copied")); } }
const dlUrl = p => `/dl?p=${enc(p)}&dl=1`;
const abs = u => location.origin + u + (u.includes("?")?"&":"?") + "code=" + CFG.code;
const DOC_RE = /\.(txt|md|csv|docx?|docm|dotx?|xlsx?|xlsm|xlsb|xltx?|pptx?|pptm|ppsx?|potx?|odt|ods|odp|rtf|epub|mobi|msg|eml|vsdx?|dwg|dxf)$/i;
const canPreview = e => !e.dir && (e.kind==="image"||e.kind==="video"||e.kind==="audio"||isPdf(e)||
  (CFG.preview ? DOC_RE.test(e.name) : /\.(txt|md|csv)$/i.test(e.name)));

/* ---------- theme & view ---------- */
function applyTheme(){ const t=localStorage.getItem("ls-theme");
  if(t) document.documentElement.dataset.theme=t; else delete document.documentElement.dataset.theme;
  const dark = t ? t==="dark" : matchMedia("(prefers-color-scheme:dark)").matches;
  $("#themeBtn").innerHTML = dark ? UI.sun : UI.moon; }
function toggleTheme(){ const cur=document.documentElement.dataset.theme
    || (matchMedia("(prefers-color-scheme:dark)").matches?"dark":"light");
  localStorage.setItem("ls-theme", cur==="dark"?"light":"dark"); applyTheme(); }
function viewMode(){ const v=localStorage.getItem("ls-view");
  if(v==="grid"||v==="list") return v;
  const vis=filtered(); const media=vis.filter(e=>e.kind==="image"||e.kind==="video").length;
  return (vis.length && media/vis.length>=0.5) ? "grid" : "list"; }

/* ---------- data ---------- */
async function load(path){
  S.path=path; S.loading=true; S.sel.clear(); render();
  const r=await fetch(`/api/list?p=${enc(path)}`, {headers:{"Accept":"application/json"}});
  if(!r.ok){ S.loading=false;
    if(path){ toast(t("load.folder_gone"), true); return load(""); }
    toast(t("load.failed"), true); render(); return; }
  const d=await r.json();
  S.entries=d.entries; S.total=d.total; S.parent=d.parent; S.next=d.next_cursor;
  S.rev=d.rev; S.shared=d.shared_count; S.loading=false;
  CFG.canUpload=d.can_upload; CFG.singleRoot=d.single_root;
  syncUpload();
  history.replaceState(null,"", path?`/?p=${enc(path)}`:"/");
  render(); zipInfo(path);
}
async function zipInfo(path){
  $("#zipnote").innerHTML="";
  if(!S.entries.some(e=>e.dir) && S.entries.length===0) return;
  try{
    const r=await fetch(`/api/zipinfo?p=${enc(path)}`); if(!r.ok) return;
    const d=await r.json(); if(path!==S.path) return;
    if(!d.resumable) $("#zipnote").innerHTML =
      `<span class="note">${t("zip.cannot_resume_note", {size: human(d.size)+(d.truncated?"+":"")})}</span>`;
  }catch(e){}
}
async function loadMore(){
  if(S.next===null||S.next===undefined) return;
  const btn=$("#more"); if(btn) btn.textContent=t("loadmore.loading");
  const r=await fetch(`/api/list?p=${enc(S.path)}&cursor=${S.next}`);
  if(!r.ok){ toast(t("loadmore.failed"), true); return; }
  const d=await r.json();
  S.entries=S.entries.concat(d.entries); S.next=d.next_cursor; render();
}
async function loadNextPage(){
  if(S.next===null||S.next===undefined) return false;
  const r=await fetch(`/api/list?p=${enc(S.path)}&cursor=${S.next}`);
  if(!r.ok){ toast(t("loadmore.failed"), true); return false; }
  const d=await r.json();
  S.entries=S.entries.concat(d.entries); S.next=d.next_cursor;
  return true;
}
const filtered = () => { const q=S.filter.trim().toLowerCase();
  return q ? S.entries.filter(e=>e.name.toLowerCase().includes(q)) : S.entries; };

/* ---------- sorting (Finder-style) ---------- */
const KEYS = ["name","mtime","size","kind"];
function sorted(list){
  const coll = new Intl.Collator(LANG, {numeric:true, sensitivity:"base"});
  const dir = sortDir==="desc" ? -1 : 1;
  return list.slice().sort((a,b)=>{
    if(a.dir!==b.dir) return a.dir ? -1 : 1;      /* folders always on top */
    let va, vb;
    if(sortKey==="size"){ va=a.size; vb=b.size;
      if(va===null||va===undefined) va=-1;
      if(vb===null||vb===undefined) vb=-1;
      return (va-vb)*dir || coll.compare(a.name,b.name); }
    if(sortKey==="kind"){ va=kindLabel(a.kind); vb=kindLabel(b.kind);
      return coll.compare(va,vb)*dir || coll.compare(a.name,b.name); }
    if(sortKey==="mtime"){ return (a.mtime-b.mtime)*dir || coll.compare(a.name,b.name); }
    return coll.compare(a.name,b.name)*dir;
  });
}
function setSort(key){
  if(sortKey===key){ sortDir = sortDir==="asc" ? "desc" : "asc"; }
  else { sortKey=key; sortDir="asc"; }
  localStorage.setItem("ls-sort",sortKey); localStorage.setItem("ls-dir",sortDir);
  render();
}

/* ---------- render ---------- */
function render(){
  const parts = S.path ? S.path.split("/") : [];
  let cr = "";
  if(!CFG.singleRoot) cr += `<button data-go="">${t("crumbs.root")}</button>`;
  parts.forEach((seg,i)=>{
    const target = parts.slice(0,i+1).join("/");
    const last = i===parts.length-1;
    if(i||!CFG.singleRoot) cr += `<span class="sep">/</span>`;
    cr += last ? `<span class="cur">${esc(seg)}</span>`
               : `<button data-go="${escA(target)}">${esc(seg)}</button>`;
  });
  if(!parts.length) cr = `<span class="cur">${t("crumbs.root")}</span>`;
  $("#crumbs").innerHTML = cr;

  const acts=[];
  if(S.parent!==null && S.parent!==undefined)
    acts.push(`<button class="btn" data-go="${escA(S.parent)}">${UI.up}${t("action.up")}</button>`);
  if(S.entries.length){
    acts.push(`<button class="btn primary" data-zip="1">${UI.zip}${t("action.download_all_zip")}</button>`);
    acts.push(`<button class="btn" data-urls="1">${UI.link}${t("action.copy_url_list")}</button>`);
    acts.push(`<button class="btn" data-qrfolder="1">${UI.qr}${t("action.folder_qr")}</button>`);
  }
  $("#folderActions").innerHTML = acts.join("") + `<span id="zipnote"></span>`;

  const selEl=$("#selbar");
  if(S.sel.size){
    const selNames = S.entries.filter(e=>S.sel.has(e.path)).map(e=>e.name);
    selEl.innerHTML = `<div class="selbar">
      <span class="cnt">${t("selbar.selected", {n: S.sel.size})}
        <small>${selNames.slice(0,3).join(", ")}${selNames.length>3?"…":""}</small></span>
      <button class="btn primary" data-selzip="1">${UI.zip}${t("selbar.download_selection")}</button>
      <button class="btn" data-selclear="1">${t("selbar.cancel")}</button>
    </div>`;
  } else selEl.innerHTML="";

  const box=$("#content");
  if(S.loading){ box.innerHTML=`<div class="sk"></div><div class="sk"></div><div class="sk"></div>`; return; }
  const list=filtered();
  if(!list.length){
    const empty = !S.path && !S.shared;
    box.innerHTML = `<div class="empty">${UI.box}<div>${
      S.filter ? t("empty.no_matches")
      : empty ? t("empty.nothing_shared")
      : t("empty.folder_empty")}</div>${
      empty ? `<div style="margin-top:6px;font-size:12.5px;opacity:.8">
        ${t("empty.sender_preparing")}</div>` : ""}</div>`;
    return; }

  const mode=viewMode();
  $("#viewBtn").innerHTML = mode==="grid" ? UI.list : UI.grid;
  box.className = mode;
  box.innerHTML = (mode==="list" ? listHead() : "") +
    sorted(list).map((e,i)=>{
    const d=Math.min(i,22)*18, tb = thumbTag(e);
    if(mode==="grid") return `<div class="card" style="animation-delay:${d}ms">
        <div class="ph" data-open="${escA(e.path)}" data-dir="${e.dir?1:0}">${ico(e.kind,"ic")}${tb}
          <input type="checkbox" class="ck" style="position:absolute;top:8px;left:8px;z-index:2"
                 data-check="${escA(e.path)}" ${S.sel.has(e.path)?"checked":""}>
          ${canPreview(e)?`<button class="pv" data-prev="${escA(e.path)}" title="Preview">${UI.eye}</button>`:""}
          <button class="qr" data-qr="${escA(e.path)}" data-isdir="${e.dir?1:0}" title="QR">${UI.qr}</button>
        </div>
        <div class="cap">${ico(e.kind,"ic")}<span title="${escA(e.name)}">${esc(e.name)}</span>${kindTag(e)}</div>
      </div>`;
    const chk = `<input type="checkbox" class="ck" data-check="${escA(e.path)}"
        ${S.sel.has(e.path)?"checked":""} aria-label="${escA(t("aria.select",{name:e.name}))}">`;
    const act = `<div class="act">
          ${canPreview(e)?`<button class="iconbtn" data-prev="${escA(e.path)}" title="Preview">${UI.eye}</button>`:""}
          <a class="iconbtn" href="${e.dir?`/zip?p=${enc(e.path)}`:dlUrl(e.path)}" title="${t("preview.download")}">${UI.dl}</a>
          <button class="iconbtn" data-qr="${escA(e.path)}" data-isdir="${e.dir?1:0}" title="QR">${UI.qr}</button>
        </div>`;
    return `<div class="row" style="animation-delay:${d}ms">
        ${chk}
        <div class="thumb">${ico(e.kind,"ic")}${tb}</div>
        <div class="name" data-open="${escA(e.path)}" data-dir="${e.dir?1:0}"
             title="${escA(e.name)}">${esc(e.name)}</div>
        <div class="meta mono">${when(e.mtime)}</div>
        <div class="meta mono">${e.dir?"—":human(e.size)}</div>
        <div class="meta">${kindTag(e)}</div>
        ${act}
      </div>`;
  }).join("");
  if(S.total>S.entries.length) box.insertAdjacentHTML("beforeend",
    `<div class="empty" style="padding:18px 0">
       <button class="btn" id="more">${t("pagination.load_more",{n: Math.min(2000,S.total-S.entries.length)})}</button>
       <div style="margin-top:8px;font-size:12.5px">${t("pagination.showing",{a:S.entries.length,b:S.total})}</div>
     </div>`);
  const more=$("#more"); if(more) more.onclick=loadMore;
}
const esc = s => String(s).replace(/[&<>]/g, c=>({"&":"&amp;","<":"&lt;",">":"&gt;"}[c]));
const escA = s => esc(s).replace(/"/g,"&quot;");

/* Finder-style column header — click to change column, click again to flip asc/desc */
function listHead(){
  const lbl = {name:t("col.name"), mtime:"Date Modified", size:"Size", kind:"Kind"};
  const arrow = sortDir==="desc" ? "▼" : "▲";
  return `<div class="lhead" role="row"><span></span><span></span>` + KEYS.map(k=>{
    const act = sortKey===k ? ` data-active="1"` : "";
    return `<button class="col ${k==="name"?"n":"m"}" data-sort="${k}"${act}>
      <span class="arrow">${arrow}</span><span>${lbl[k]}</span></button>`;
  }).join("") + `<span class="ah">${t("col.actions")}</span></div>`;
}

/* Native lazy-loading: if a thumbnail fails, the <img> is removed and the icon
   underneath shows through instead — no separate empty state needed. */
const isPdf = e => !e.dir && /\.pdf$/i.test(e.name);
const isVideo = e => !e.dir && e.kind === "video";
const thumbTag = e => {
  const img = (CFG.thumbs && (e.kind === "image" || (CFG.pdfThumbs && isPdf(e))))
    ? `<img class="tb${isPdf(e)?' pdf':''}" loading="lazy" decoding="async" alt="" src="/thumb?p=${enc(e.path)}"
         onload="this.classList.add('on')" onerror="this.remove()">` : "";
  const v = isVideo(e)
    ? `<video class="vp" preload="metadata" muted loop playsinline data-src="/dl?p=${enc(e.path)}"></video>`
    : "";
  return img + v;
};

/* YouTube-style video preview: plays muted while hovered, stops on mouseout.
   Delegated so newly-rendered elements are covered without re-binding. */
let preview = null;
function startPreview(host){
  const v = host.querySelector("video.vp");
  if(!v || !v.dataset.src || preview === v) return;
  stopPreview();
  preview = v;
  if(!v.src) v.src = v.dataset.src;
  v.currentTime = 0.5;
  v.play().catch(()=>{});
}
function stopPreview(){
  if(!preview) return;
  const v = preview; preview = null;
  try{ v.pause(); }catch(e){}
}
document.addEventListener("mouseover", ev=>{
  const host = ev.target.closest(".ph,.thumb");
  if(host) startPreview(host);
});
document.addEventListener("mouseout", ev=>{
  const host = ev.target.closest(".ph,.thumb");
  if(!host){ stopPreview(); return; }
  if(!host.contains(ev.relatedTarget)) stopPreview();
});

function syncUpload(){
  const ub=$("#ub"); if(!ub) return;
  ub.hidden = !CFG.canUpload;
  const space = CFG.canUpload ? ub.offsetHeight + 16 : 24;
  document.documentElement.style.setProperty("--upload-space", `${space}px`);
}
if(window.ResizeObserver){ new ResizeObserver(syncUpload).observe($("#ub")); }

/* ---------- polling: the shared list can change any time from the terminal ---------- */
async function checkRev(){
  if(S.loading) return;
  try{
    const r=await fetch("/api/rev"); if(!r.ok) return;
    const d=await r.json();
    if(S.rev!==undefined && d.rev!==S.rev) load(S.path);
  }catch(e){}
}
setInterval(()=>{ if(!document.hidden) checkRev(); }, 3000);
// A phone that's just been reopened shouldn't wait for the next poll tick
addEventListener("visibilitychange", ()=>{ if(!document.hidden) checkRev(); });

/* ---------- QR ---------- */
function showQR(url, title, sub){
  $("#sheetTitle").textContent=title;
  $("#sheetSub").textContent=sub||"";
  $("#sheetUrl").textContent=url;
  $("#qrbox").innerHTML=`<img alt="QR" src="/qr?u=${enc(url)}">`;
  $("#modal").classList.add("on");
  $("#sheetCopy").onclick=()=>copy(url,t("qr.link_copied"));
  $("#sheetOpen").onclick=()=>{ location.href=url; };
}

/* ---------- document preview ---------- */
const PV_ARROWS = {
  prev:'<svg viewBox="0 0 24 24"><path d="m14 6-6 6 6 6"/></svg>',
  next:'<svg viewBox="0 0 24 24"><path d="m10 6 6 6-6 6"/></svg>',
};
let pvList = [];          /* previewable entries in the current listing, display order */
let pvIdx = -1;           /* index of the file currently shown */
function pvNeighbors(){
  pvList = sorted(filtered()).filter(canPreview);
  pvIdx = pvList.findIndex(e => e.path === $("#pvTitle").dataset.path);
}
function pvShow(i){
  if(i < 0 || i >= pvList.length) return;
  showPreview(pvList[i].path);
}
async function pvStep(d){
  pvNeighbors();
  if(pvIdx < 0) return;
  /* The listing is paginated. Fetch the following chunk before deciding the
     current last item has no next preview. */
  if(d > 0 && pvIdx >= pvList.length-1 && S.next !== null && S.next !== undefined){
    if(!(await loadNextPage())) return;
    pvNeighbors();
    render();
  }
  pvShow(pvIdx + d);
}
function pvSyncNav(){
  const at = pvIdx >= 0 ? `${pvIdx+1} / ${pvList.length}` : "";
  $("#pvPrev").disabled = pvIdx <= 0;
  $("#pvNext").disabled = pvIdx < 0 || (pvIdx >= pvList.length-1 &&
    (S.next === null || S.next === undefined));
  $("#pvCount").textContent = at;
  $("#pvPrev").style.display = $("#pvNext").style.display =
    $("#pvCount").style.display = pvList.length ? "" : "none";
}
function showPreview(p){
  const tEl = $("#pvTitle");
  tEl.textContent = p.split("/").pop();
  tEl.dataset.path = p;
  pvNeighbors();
  pvSyncNav();
  const video = isVideo(S.entries.find(e => e.path === p) || {});
  $("#pvFrame").hidden = video;
  $("#pvVideo").hidden = !video;
  if(video) $("#pvVideo").src = `/dl?p=${enc(p)}`;
  else $("#pvFrame").src = `/preview?p=${enc(p)}`;
  $("#pvDl").href = dlUrl(p);
  $("#pvModal").classList.add("on");
}
function hidePreview(){
  if(!$("#pvModal").classList.contains("on")) return;
  if(document.fullscreenElement) document.exitFullscreen().catch(()=>{});
  $("#pvModal").classList.remove("on");
  $("#pvFrame").src = "about:blank";  /* stop any media still playing in the iframe */
  const video=$("#pvVideo");
  try{ video.pause(); }catch(e){}
  video.removeAttribute("src"); video.load();
}

/* ---------- upload ---------- */
function upload(files){
  [...files].forEach(f=>{
    const el=document.createElement("div"); el.className="job";
    el.innerHTML=`<span class="nm">${esc(f.name)}</span>
      <span class="pb"><i style="width:0%"></i></span><span class="st">0%</span>`;
    $("#jobs").append(el);
    const bar=el.querySelector("i"), st=el.querySelector(".st");
    const xhr=new XMLHttpRequest(); const t0=Date.now();
    xhr.open("PUT", `/up?name=${enc(f.name)}&p=${enc(S.path)}`);
    xhr.upload.onprogress=ev=>{
      if(!ev.lengthComputable) return;
      const pct=ev.loaded/ev.total, sec=(Date.now()-t0)/1000;
      const sp=ev.loaded/Math.max(sec,.001), left=(ev.total-ev.loaded)/Math.max(sp,1);
      bar.style.width=(pct*100).toFixed(1)+"%";
      st.textContent=`${human(sp)}/s · ${left>90?Math.round(left/60)+"m":Math.round(left)+"s"}`;
    };
    xhr.onload=()=>{ if(xhr.status<300){ bar.style.width="100%"; st.textContent=t("upload.done");
        setTimeout(()=>el.remove(),1800); load(S.path); }
      else { st.textContent=t("upload.failed_status"); el.style.color="var(--warn)";
        try{toast(JSON.parse(xhr.responseText).error,true)}catch(e){toast(t("upload.failed_toast"),true)} } };
    xhr.onerror=()=>{ st.textContent=t("upload.failed_status"); toast(t("upload.failed_toast"), true); };
    xhr.send(f);
  });
}

/* ---------- events ---------- */
document.addEventListener("click", ev=>{
  const t=ev.target.closest("[data-go],[data-open],[data-qr],[data-prev],[data-hash],[data-zip],[data-urls],[data-qrfolder],[data-selzip],[data-selclear],[data-sort]");
  if(!t) return;
  if(t.dataset.go!==undefined){ load(t.dataset.go); return; }
  if(t.dataset.open!==undefined){
    if(t.dataset.dir==="1") load(t.dataset.open);
    else location.href=`/dl?p=${enc(t.dataset.open)}`;
    return; }
  if(t.dataset.qr!==undefined){ ev.preventDefault();
    const p=t.dataset.qr, dir=t.dataset.isdir==="1";
    const u=abs(dir?`/zip?p=${enc(p)}`:dlUrl(p));
    showQR(u, p.split("/").pop(), dir?window.t("qr.scan_download_folder"):window.t("qr.scan_download_file"));
    return; }
  if(t.dataset.prev!==undefined){ ev.preventDefault(); showPreview(t.dataset.prev); return; }
  if(t.dataset.qrfolder!==undefined){
    showQR(abs(S.path?`/?p=${enc(S.path)}`:"/"), S.path.split("/").pop()||window.t("qr.all_files"),
           window.t("qr.scan_open_listing")); return; }
  if(t.dataset.zip!==undefined){ location.href=`/zip?p=${enc(S.path)}`; return; }
  if(t.dataset.urls!==undefined){
    fetch(`/urls?p=${enc(S.path)}`).then(r=>r.text()).then(txt=>{
      const n=txt.trim().split("\n").length;
      copy(txt, window.t("urls.copied", {n})); }); return; }
  if(t.dataset.hash!==undefined){ ev.preventDefault(); toast(window.t("hash.calculating"));
    fetch(`/api/hash?p=${enc(t.dataset.hash)}`).then(r=>r.json())
      .then(d=>d.sha256?copy(d.sha256,window.t("hash.copied")):toast(window.t("hash.failed"),true)); return; }
  if(t.dataset.selzip!==undefined){
    if(!S.sel.size) return;
    const q=[...S.sel].map(x=>"p="+enc(x)).join("&");
    location.href="/zip?"+q; return; }
  if(t.dataset.selclear!==undefined){ S.sel.clear(); render(); return; }
  if(t.dataset.sort!==undefined){ setSort(t.dataset.sort); return; }
});
document.addEventListener("change", ev=>{
  const cb=ev.target.closest("input.ck");
  if(!cb) return;
  if(cb.checked) S.sel.add(cb.dataset.check); else S.sel.delete(cb.dataset.check);
  render();
});
$("#modal").onclick = e => { if(e.target.id==="modal") $("#modal").classList.remove("on"); };
$("#pvModal").onclick = e => { if(e.target.id==="pvModal") hidePreview(); };
$("#pvClose").onclick = hidePreview;
$("#pvPrev").innerHTML = PV_ARROWS.prev; $("#pvNext").innerHTML = PV_ARROWS.next;
$("#pvPrev").onclick = () => pvStep(-1);
$("#pvNext").onclick = () => pvStep(1);
if(document.fullscreenEnabled){
  $("#pvFull").onclick = () => document.fullscreenElement
    ? document.exitFullscreen()
    : $("#pvFull").closest(".pvbox").requestFullscreen();
} else {
  $("#pvFull").remove();
}
addEventListener("keydown", e=>{ if(e.key==="Escape"){ $("#modal").classList.remove("on"); hidePreview(); }
  if(e.key==="ArrowLeft" && $("#pvModal").classList.contains("on")) pvStep(-1);
  if(e.key==="ArrowRight" && $("#pvModal").classList.contains("on")) pvStep(1);
  if(e.key==="/" && document.activeElement!==$("#q")){ e.preventDefault(); $("#q").focus(); } });
$("#q").oninput = e => { S.filter=e.target.value; render(); };
$("#themeBtn").onclick = toggleTheme;
$("#langBtn").onclick = toggleLang;
$("#viewBtn").onclick = () => { localStorage.setItem("ls-view", viewMode()==="grid"?"list":"grid"); render(); };
$("#codeChip").onclick = () => showQR(abs("/"), t("qr.access_code_title",{code:CFG.code}), t("qr.scan_signin"));
$("#qrTop").onclick = () => showQR(abs(S.path?`/?p=${enc(S.path)}`:"/"), t("qr.this_page"), t("qr.scan_open_phone"));

$("#pick").onchange = e => { upload(e.target.files); e.target.value=""; };
let depth=0;
addEventListener("dragenter", e=>{ if(!CFG.canUpload) return; e.preventDefault();
  if(++depth===1) $("#drop").classList.add("on"); });
addEventListener("dragover", e=>{ if(CFG.canUpload) e.preventDefault(); });
addEventListener("dragleave", e=>{ if(!CFG.canUpload) return;
  if(--depth<=0){ depth=0; $("#drop").classList.remove("on"); } });
addEventListener("drop", e=>{ if(!CFG.canUpload) return; e.preventDefault(); depth=0;
  $("#drop").classList.remove("on");
  if(e.dataTransfer.files.length) upload(e.dataTransfer.files); });
$("#qrTop").innerHTML = UI.qr;
window.t = t;
syncUpload();
applyTheme();
applyStatic();
load(S.path);
"""

SHELL = r"""<!doctype html>
<html lang="__LANG__"><head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover">
<meta name="color-scheme" content="light dark">
<title>__TITLE__</title>
<style>__CSS__</style>
</head><body>
<div class="bgfx"></div>
<header class="top">
  <div class="brand">
    <svg viewBox="0 0 24 24" fill="none" stroke="url(#g)" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
      <defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1">
        <stop offset="0" stop-color="var(--accent)"/><stop offset="1" stop-color="var(--accent2)"/>
      </linearGradient></defs>
      <circle cx="6" cy="12" r="2.6"/><circle cx="18" cy="6" r="2.6"/><circle cx="18" cy="18" r="2.6"/>
      <path d="m8.4 10.7 7.2-3.4M8.4 13.3l7.2 3.4"/>
    </svg>
    <span>share<b>·</b>lan</span>
  </div>
  <div class="spacer"></div>
  <button class="chip" id="codeChip" data-i18n-title="header.code_chip_title">__CODE__ <small data-i18n="header.code_label">code</small></button>
  <button class="iconbtn" id="qrTop" data-i18n-title="header.qr_top_title"></button>
  <button class="iconbtn" id="themeBtn" data-i18n-title="header.theme_title"></button>
  <button class="iconbtn txt" id="langBtn" data-i18n-title="header.lang_title">EN</button>
</header>
<main>
  <div class="bar">
    <nav class="crumbs" id="crumbs"></nav>
    <div class="tools">
      <label class="search">
        <svg viewBox="0 0 24 24"><circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/></svg>
        <input id="q" type="search" data-i18n-ph="search.placeholder" data-i18n-aria="search.aria" placeholder="Search this folder…" aria-label="Search">
      </label>
      <button class="iconbtn" id="viewBtn" data-i18n-title="header.view_title"></button>
    </div>
  </div>
  <div class="actions" id="folderActions"></div>
  <div id="selbar"></div>
  <div id="content" class="list"></div>
</main>
__UPLOAD__
<div class="drop" id="drop"><div data-i18n="drop.hint">Drop here to send</div></div>
<div class="modal" id="modal"><div class="sheet">
  <h3 id="sheetTitle"></h3><p id="sheetSub"></p>
  <div class="qrbox" id="qrbox"></div>
  <div class="url" id="sheetUrl"></div>
  <div class="row2">
    <button id="sheetCopy" data-i18n="modal.copy_link">Copy link</button>
    <button id="sheetOpen" class="primary" data-i18n="modal.open">Open</button>
  </div>
</div></div>
<div class="modal pv" id="pvModal">
  <div class="pvbox">
    <header class="pvhead">
      <b id="pvTitle"></b><small data-i18n="preview.unchanged_note">Preview — original file is unchanged</small>
      <span class="pvspring"></span>
      <button class="pvnav" id="pvPrev" data-i18n-title="preview.prev_title"></button>
      <span id="pvCount" class="pvcount"></span>
      <button class="pvnav" id="pvNext" data-i18n-title="preview.next_title"></button>
      <button class="iconbtn" id="pvFull" data-i18n-title="preview.fullscreen_title">
        <svg viewBox="0 0 24 24"><path d="M9 4H4v5M15 4h5v5M9 20H4v-5M15 20h5v-5"/></svg>
      </button>
      <a class="btn" id="pvDl" href="#" data-i18n="preview.download">Download</a>
      <button class="iconbtn" id="pvClose" data-i18n-title="preview.close_title">✕</button>
    </header>
    <div class="pvbody">
      <iframe id="pvFrame" data-i18n-title="preview.iframe_title" title="Document preview"></iframe>
      <video id="pvVideo" controls controlsList="nofullscreen" playsinline webkit-playsinline preload="metadata" hidden></video>
    </div>
  </div>
</div>
<div class="toasts" id="toasts"></div>
<script>__JS__</script>
</body></html>"""

UPLOAD_BAR = r"""<div class="ub" id="ub" hidden>
  <div class="jobs" id="jobs"></div>
  <div class="inner">
    <label class="btn primary" for="pick">
      <svg viewBox="0 0 24 24"><path d="M12 20V8m0 0-4 4m4-4 4 4M4 4h16"/></svg><span data-i18n="upload.send_files">Send files</span>
    </label>
    <input id="pick" type="file" multiple hidden>
    <div class="hint" data-i18n="upload.drag_hint">Or drag files anywhere on this page</div>
  </div>
</div>"""

ERROR_PAGE = r"""<!doctype html><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>__CODE__</title>
<style>body{margin:0;min-height:100vh;display:grid;place-items:center;background:#0a0c12;
color:#e9ebf5;font:15px/1.6 -apple-system,BlinkMacSystemFont,"Segoe UI",sans-serif}
@media(prefers-color-scheme:light){body{background:#f4f6fb;color:#121420}}
div{text-align:center;padding:30px}b{font-size:44px;display:block;opacity:.25;letter-spacing:-.03em}
a{color:#8b7bff}</style>
<div><b>__CODE__</b>__MSG__<p><a href="/">__BACK__</a></p></div>"""

LOGIN_PAGE = r"""<!doctype html><html lang="__LANG__"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover">
<meta name="color-scheme" content="light dark"><title>__TITLE__</title>
<style>__CSS__
.wrap{min-height:100vh;display:grid;place-items:center;padding:24px}
.box{width:100%;max-width:340px;text-align:center;background:var(--card);
  border:1px solid var(--line);border-radius:22px;padding:30px 26px;box-shadow:var(--shadow);
  backdrop-filter:blur(14px);animation:pop .3s;position:relative}
.box .langtoggle{position:absolute;top:14px;right:14px}
.box h1{margin:14px 0 4px;font-size:19px;letter-spacing:-.02em}
.box p{margin:0 0 20px;color:var(--muted);font-size:13px}
.box input{width:100%;height:58px;text-align:center;font-size:27px;font-weight:650;
  letter-spacing:.42em;text-indent:.42em;border-radius:14px;border:1px solid var(--line);
  background:var(--card2);outline:none;transition:border-color .15s}
.box input:focus{border-color:var(--accent)}
.box button[type=submit]{width:100%;height:46px;margin-top:12px;border-radius:14px;font-weight:650;
  background:linear-gradient(135deg,var(--accent),var(--accent2));color:#fff}
.err{color:var(--warn);font-size:13px;margin-top:14px;font-weight:550}
.logo{width:44px;height:44px}</style></head><body>
<div class="bgfx"></div>
<div class="wrap"><form class="box" method="post" action="/login">
  <button type="button" class="iconbtn txt langtoggle" id="langBtn" title="__LANG_TITLE__" __LANG_HIDDEN__>__LANG_UPPER__</button>
  <svg class="logo" viewBox="0 0 24 24" fill="none" stroke="var(--accent)" stroke-width="1.7"
       stroke-linecap="round" stroke-linejoin="round">
    <circle cx="6" cy="12" r="2.6"/><circle cx="18" cy="6" r="2.6"/><circle cx="18" cy="18" r="2.6"/>
    <path d="m8.4 10.7 7.2-3.4M8.4 13.3l7.2 3.4"/></svg>
  <h1>__HEADING__</h1>
  <p>__SUBTEXT__</p>
  <input name="code" inputmode="numeric" pattern="[0-9]*" autocomplete="off"
         maxlength="12" autofocus aria-label="__INPUT_ARIA__">
  <input type="hidden" name="next" value="__NEXT__">
  <button type="submit">__SUBMIT__</button>
  __ERR__
</form></div>
<script>
document.getElementById("langBtn").onclick = function(){
  var langs = __LANGS_JSON__;
  var i = langs.indexOf("__LANG__");
  var next = langs[(i + 1) % langs.length];
  document.cookie = "sl_lang=" + next + "; path=/; max-age=31536000; SameSite=Lax";
  location.reload();
};
</script>
</body></html>"""


def login_page(err="", nxt="/", lang=i18n.DEFAULT_LANG):
    return (
        LOGIN_PAGE.replace("__CSS__", CSS)
        .replace("__LANGS_JSON__", json.dumps(list(i18n.LANGS)))
        .replace("__LANG_HIDDEN__", "" if len(i18n.LANGS) > 1 else "hidden")
        .replace("__LANG__", lang)
        .replace("__LANG_UPPER__", lang.upper())
        .replace("__LANG_TITLE__", html.escape(i18n.t("header.lang_title", lang)))
        .replace("__TITLE__", html.escape(i18n.t("login.title", lang)))
        .replace("__HEADING__", html.escape(i18n.t("login.heading", lang)))
        .replace("__SUBTEXT__", html.escape(i18n.t("login.subtext", lang)))
        .replace("__INPUT_ARIA__", html.escape(i18n.t("login.input_aria", lang), quote=True))
        .replace("__SUBMIT__", html.escape(i18n.t("login.submit", lang)))
        .replace("__NEXT__", html.escape(nxt, quote=True))
        .replace("__ERR__", f'<div class="err">{html.escape(err)}</div>' if err else "")
    )


def page_html(lang=i18n.DEFAULT_LANG):
    try:
        initial_target = resolve(ST.initial_path)
    except (Missing, Denied):
        initial_target = None
    cfg = {
        "initial": ST.initial_path,
        "code": ST.code,
        "canUpload": can_upload_here(initial_target),
        "thumbs": HAVE_PIL,
        "pdfThumbs": HAVE_PDF,
        "preview": HAVE_GROUPDOCS,
        "singleRoot": ST.single_root,
        "lang": lang,
        "langs": list(i18n.LANGS),
    }
    title = os.path.basename(next(iter(ST.mounts))) if len(ST.mounts) == 1 else "share·lan"
    return (
        SHELL.replace("__LANG__", lang)
        .replace("__CSS__", CSS)
        .replace(
            "__JS__",
            JS.replace("__CFG__", json.dumps(cfg)).replace(
                "__STRINGS__", json.dumps(i18n.flat_table())
            ),
        )
        .replace("__TITLE__", html.escape(title))
        .replace("__CODE__", html.escape(ST.code))
        .replace("__UPLOAD__", UPLOAD_BAR)  # always present, hidden via JS
    )
