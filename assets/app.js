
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
