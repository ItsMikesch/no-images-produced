const invoke = window.__TAURI__?.core.invoke;
const listen = window.__TAURI__?.event.listen;
const el = (id) => document.getElementById(id);
const state = {
  records: [], activity: [], attempts: [], metadata: new Map(), drafts: new Map(),
  selected: null, browserPreview: null, page: "desk", tab: "preview",
  busy: false, browserReady: false, scanning: null,
};
const pages = {
  desk: ["Research Desk", "Your PDFs, media findings, and notes in one workspace."],
  browser: ["DOJ Browser", "Search the library and import the PDFs you want to research."],
  add: ["Add PDFs", "Import existing DOJ PDF references into your collection."],
  activity: ["Activity", "Review imports and previous media scans."],
  settings: ["Settings", "Manage your local scan preferences."],
};
const tabs = ["preview", "media", "notes"];
el("desk-preview").append(el("preview-template").content.cloneNode(true));

function status(message, error = false) {
  el("status").textContent = message;
  el("status").classList.toggle("error", error);
}

function updateControls() {
  const record = selectedRecord();
  el("import-page").disabled = state.busy || !state.browserReady;
  for (const id of ["import-text", "save-summary"]) el(id).disabled = state.busy;
  el("scan").disabled = state.busy || !state.browserReady || !record || record.verified_pdf;
  el("pdf-has-content").disabled = state.busy || !record;
  el("pdf-has-content").checked = Boolean(record?.verified_pdf);
  el("open-source").disabled = state.busy || !previewUrl();
  el("save-preview").disabled = state.busy;
}

async function action(work, message) {
  if (state.busy) return;
  state.busy = true;
  updateControls();
  if (message) status(message);
  try {
    if (!invoke) throw new Error("Open this workspace through the Tauri desktop app.");
    await work();
  } catch (error) {
    status(error.message || String(error), true);
  } finally {
    state.busy = false;
    updateControls();
  }
}

function node(tag, text, className) {
  const element = document.createElement(tag);
  element.textContent = text;
  if (className) element.className = className;
  return element;
}

function icon(name) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  const use = document.createElementNS(svg.namespaceURI, "use");
  use.setAttribute("href", "icons.svg#" + name);
  svg.setAttribute("aria-hidden", "true");
  svg.append(use);
  return svg;
}

function filename(url) {
  return new URL(url).pathname.split("/").pop();
}

function dataset(url) {
  return decodeURIComponent(new URL(url).pathname.split("/").at(-2));
}

function recordById(id) {
  return state.records.find((record) => record.id === id);
}

function selectedRecord() {
  return recordById(state.selected);
}

function previewUrl() {
  return state.page === "browser" ? state.browserPreview : selectedRecord()?.url ?? null;
}

function analysisFor(record) {
  return state.metadata.get(record.id);
}

function indexLibrary() {
  state.metadata = new Map(state.records.map(({ id, url }) => [id, { url, scan: null, source: null, attempts: [], media: new Map() }]));
  for (const item of state.activity) {
    const meta = state.metadata.get(item.record_id);
    if (meta && !meta.scan && item.kind === "Scan") meta.scan = item;
  }
  for (const attempt of state.attempts) {
    const meta = state.metadata.get(attempt.record_id);
    if (!meta) continue;
    if (!meta.source && attempt.url === meta.url) meta.source = attempt;
    if (attempt.run_id === meta.scan?.id) meta.attempts.push(attempt);
    if (attempt.outcome === "Verified" && !meta.media.has(attempt.url)) meta.media.set(attempt.url, attempt);
  }
}

function scanState(record) {
  const { scan, attempts, media } = analysisFor(record);
  if (state.scanning === record.id) return { label: "Scanning", tone: "queued", queued: true };
  if (record.verified_pdf) return { label: "Media scan skipped", tone: "neutral", queued: false };
  if (!scan) return { label: "Queued", tone: "queued", queued: true };
  if (attempts.some((attempt) => attempt.outcome === "Blocked")) return { label: "Blocked", tone: "blocked", queued: true };
  if (!/^\d+ verified \/ \d+ checked$/.test(scan.detail)) return { label: "Needs attention", tone: "blocked", queued: true };
  return media.size
    ? { label: "Verified media", tone: "verified", queued: false }
    : { label: "Scan complete", tone: "neutral", queued: false };
}

function renderCollection({ selectionChanged = false } = {}) {
  const query = el("filter").value.trim().toLowerCase();
  const filter = el("status-filter").value;
  const matches = state.records.filter((record) => {
    const { url, summary } = record;
    if (!(filename(url) + " " + dataset(url) + " " + summary).toLowerCase().includes(query)) return false;
    if (filter === "favorites") return record.favorite;
    const queue = scanState(record).queued;
    if (filter === "queue") return queue;
    if (filter === "media") return analysisFor(record).media.size > 0;
    if (filter === "complete") return !queue && Boolean(analysisFor(record).scan);
    return true;
  });
  if (selectionChanged && !matches.some(({ id }) => id === state.selected)) {
    state.selected = matches[0]?.id ?? null;
  }
  el("count").textContent = matches.length === state.records.length ? matches.length : matches.length + " / " + state.records.length;
  const rows = el("records");
  const previousScroll = rows.scrollTop;
  const fragment = document.createDocumentFragment();
  for (const record of matches) {
    const { label, tone } = scanState(record);
    const mediaCount = analysisFor(record).media.size;
    const button = node("button", "", "record-choice");
    button.setAttribute("aria-current", String(state.selected === record.id));
    const text = node("span", "", "row-text");
    text.append(node("strong", filename(record.url)), node("small", dataset(record.url)));
    const detail = node("span", "", "row-detail");
    detail.append(node("span", label, "status-label " + tone));
    if (mediaCount) detail.append(node("small", mediaCount + " media"));
    const body = node("span", "", "row-body");
    body.append(text, detail);
    button.append(icon("file"), body);
    button.addEventListener("click", () => {
      state.selected = record.id;
      for (const choice of rows.querySelectorAll(".record-choice")) choice.setAttribute("aria-current", String(choice === button));
      renderRecord();
      updateControls();
      requestPaneSync();
    });
    const row = node("div", "", "collection-row");
    const star = node("button", "", "favorite-star icon-button");
    star.id = "favorite-" + record.id;
    star.title = record.favorite ? "Remove from favorites" : "Add to favorites";
    star.setAttribute("aria-label", "Favorite " + filename(record.url));
    star.setAttribute("aria-pressed", String(record.favorite));
    star.append(icon("star"));
    star.addEventListener("click", () => {
      const favorite = !record.favorite;
      action(async () => {
        await invoke("set_pdf_favorite", { id: record.id, favorite });
        const hadFocus = document.activeElement === star;
        await refresh();
        if (hadFocus && document.activeElement === document.body) {
          (el(star.id) ?? rows.querySelector(".favorite-star") ?? el("status-filter")).focus();
        }
        status(filename(record.url) + (favorite ? " · Added to favorites" : " · Removed from favorites"));
      });
    });
    row.append(button, star);
    fragment.append(row);
  }
  if (!matches.length) {
    const empty = filter === "favorites" && !query ? "Star a PDF to add it to Favorites." :
      state.records.length ? "No PDFs match these filters." : "No PDFs saved yet.";
    fragment.append(node("p", empty, "empty-text"));
  }
  rows.replaceChildren(fragment);
  rows.scrollTop = previousScroll;
}

function renderPreview() {
  const url = previewUrl();
  el("preview-name").textContent = state.page === "browser" && url ? filename(url) : "";
  el("preview-empty").hidden = Boolean(url);
  el("save-preview").hidden = state.page !== "browser" || !url;
}

function openLink(url) {
  return action(() => invoke("open_record_link", { url }));
}

function renderMedia(media) {
  const results = el("media-results");
  const overview = el("media-overview");
  el("media-tab-label").textContent = media.length ? "Media (" + media.length + ")" : "Media";
  el("media-heading").textContent = "Media findings (" + media.length + ")";
  results.replaceChildren(...media.map((attempt) => {
    const row = node("div", "", "media-row");
    row.append(icon("play"));
    const label = node("span", filename(attempt.url), "media-name");
    label.title = attempt.url;
    label.append(node("small", attempt.mime));
    const open = node("button", "Open");
    open.addEventListener("click", () => openLink(attempt.url));
    const copy = node("button", "Copy link");
    copy.addEventListener("click", async () => {
      try {
        await navigator.clipboard.writeText(attempt.url);
        status("Verified link copied.");
      } catch {
        status(attempt.url);
      }
    });
    const actions = node("div", "", "actions");
    actions.append(open, copy);
    row.append(label, actions);
    return row;
  }));
  overview.replaceChildren(...media.slice(0, 3).map((attempt) => {
    const button = node("button", "", "media-chip");
    button.append(icon("play"), node("span", filename(attempt.url)));
    button.title = "Open " + filename(attempt.url);
    button.addEventListener("click", () => openLink(attempt.url));
    return button;
  }));
  if (!media.length) {
    results.append(node("p", "No verified media for this PDF yet.", "empty-text"));
    overview.append(node("p", "No verified media for this PDF yet.", "empty-text"));
  }
}

function renderRecord() {
  const record = selectedRecord();
  el("record").hidden = !record;
  el("record-empty").hidden = Boolean(record);
  el("record-empty-title").textContent = state.records.length ? "No PDF selected" : "No PDFs saved yet";
  el("record-empty-detail").textContent = state.records.length ?
    "Change the filters or select a PDF from the collection." :
    "Import a DOJ results page or add a list of PDF links.";
  if (!record) return;
  const { scan, source, attempts, media } = analysisFor(record);
  const { label, tone } = scanState(record);
  el("record-title").textContent = filename(record.url);
  el("record-status").textContent = label;
  el("record-status").className = "badge " + tone;
  const scanMeta = scan ? " · Last scan " + new Date(scan.at).toLocaleString()
    : record.verified_pdf ? "" : " · Awaiting first scan";
  el("record-meta").textContent = dataset(record.url) + scanMeta;
  el("record-meta").title = scan?.detail ?? record.url;
  const sourceStatus = el("source-status");
  const found = [...media.values()];
  const showNotice = !found.length && !record.verified_pdf && source?.outcome === "No Images Produced notice";
  sourceStatus.classList.toggle("source-notice", showNotice);
  sourceStatus.classList.toggle("source-success", found.length > 0);
  sourceStatus.textContent = found.length
    ? "Verified media found: " + found.map((attempt) => filename(attempt.url)).join(", ")
    : record.verified_pdf ? "No media scan needed · Marked in Preview" : ({
    "No Images Produced notice": "No Images Produced notice. Use Scan media to check for alternate files.",
    "Document text found": "PDF document text found. You can review it in Preview.",
    "PDF confirmed": "PDF format confirmed. Page content could not be classified.",
  })[source?.outcome] ?? (source ? "Source PDF: " + source.outcome : "Source PDF: not yet checked");
  el("summary").value = state.drafts.get(record.id) ?? record.summary;
  el("notes-overview").textContent = record.summary || "No saved notes for this PDF yet.";
  renderMedia(found);
  el("record-attempts-box").hidden = !scan;
  el("record-attempts").replaceChildren();
  if (scan) {
    el("record-attempts").append(node("li", scan.detail));
    for (const attempt of attempts) {
      el("record-attempts").append(node("li", filename(attempt.url) + " · " + attempt.outcome + (attempt.status ? " · HTTP " + attempt.status : "")));
    }
  }
  renderPreview();
}
function renderActivity() {
  const history = el("history");
  const attemptsByRun = new Map();
  for (const attempt of state.attempts) {
    if (!attemptsByRun.has(attempt.run_id)) attemptsByRun.set(attempt.run_id, []);
    attemptsByRun.get(attempt.run_id).push(attempt);
  }
  history.replaceChildren(...state.activity.map((item) => {
    const entry = node("article", "", "history-entry");
    const record = recordById(item.record_id);
    entry.append(node("strong", item.kind + (record ? " · " + filename(record.url) : "")),
      node("time", new Date(item.at).toLocaleString()), node("p", item.detail));
    const attempts = attemptsByRun.get(item.id);
    if (attempts?.length) {
      const detail = node("details", "");
      const list = node("ul", "", "attempts");
      list.append(...attempts.map((attempt) => node("li", filename(attempt.url) + " · " + attempt.outcome +
        (attempt.status ? " · HTTP " + attempt.status : ""))));
      detail.append(node("summary", "Scan attempts"), list);
      entry.append(detail);
    }
    return entry;
  }));
  if (!state.activity.length) history.append(node("p", "Imports and scan runs will appear here."));
}



async function refresh(preferredUrl) {
  Object.assign(state, await invoke("load_library"));
  indexLibrary();
  if (preferredUrl) state.selected = state.records.find(({ url }) => url === preferredUrl)?.id ?? state.selected;
  state.selected ??= state.records[0]?.id ?? null;
  renderCollection({ selectionChanged: true });
  renderRecord();
  renderActivity();
  updateControls();
  requestPaneSync();
}
function paneBounds(host) {
  const rect = host.getBoundingClientRect();
  if (rect.width < 10 || rect.height < 10) return null;
  return { x: rect.left + 1, y: rect.top + 1, width: rect.width - 2, height: rect.height - 2 };
}

// Serialize resize and navigation updates so native views never apply stale bounds.
let frame = 0;
let synchronizing = false;
let pending = false;
let lastLayout = "";
let lastPreviewUrl = null;
async function syncPanes() {
  frame = 0;
  if (synchronizing) {
    pending = true;
    return;
  }
  const browser = state.page === "browser" ? paneBounds(el("doj-host")) : null;
  const showPreview = (state.page === "browser" || (state.page === "desk" && state.tab === "preview")) && previewUrl();
  const preview = showPreview ? paneBounds(el("pdf-host")) : null;
  const args = { browser, preview, previewUrl: preview ? previewUrl() : null };
  const layout = JSON.stringify(args);
  if (layout === lastLayout || !invoke) return;
  synchronizing = true;
  try {
    await invoke("sync_panes", { ...args, changePreview: args.previewUrl !== lastPreviewUrl });
    lastLayout = layout;
    if (args.previewUrl) lastPreviewUrl = args.previewUrl;
  } catch (error) {
    status(error.message || String(error), true);
    el("browser-placeholder").textContent = "The DOJ browser could not start. Switch tabs to retry.";
  } finally {
    synchronizing = false;
    if (pending) {
      pending = false;
      requestPaneSync();
    }
  }
}

function requestPaneSync() {
  if (!frame) frame = requestAnimationFrame(syncPanes);
}


function showPage(page) {
  if (!Object.hasOwn(pages, page)) return;
  state.page = page;
  const [title, description] = pages[page];
  el("page-title").textContent = title;
  el("page-description").textContent = description;
  el("search-box").hidden = page !== "desk";
  el("add-pdfs").hidden = page !== "desk";
  el("import-page").hidden = page !== "browser";
  if (page === "desk" || page === "browser") el(page + "-preview").append(el("preview-panel"));
  for (const key of Object.keys(pages)) el("page-" + key).hidden = key !== page;
  for (const button of document.querySelectorAll(".rail [data-page]")) {
    if (button.dataset.page === page) button.setAttribute("aria-current", "page");
    else button.removeAttribute("aria-current");
  }
  renderPreview();
  updateControls();
  requestPaneSync();
}

function showTab(tab, focus = false) {
  if (!tabs.includes(tab)) return;
  state.tab = tab;
  for (const key of tabs) {
    const selected = key === tab;
    const button = el("tab-" + key);
    button.setAttribute("aria-selected", String(selected));
    button.tabIndex = selected ? 0 : -1;
    el("record-" + key).hidden = !selected;
  }
  if (focus) el("tab-" + tab).focus();
  requestPaneSync();
}
function readPreferences() {
  try {
    return JSON.parse(localStorage.getItem("workspace-preferences")) || {};
  } catch {
    return {};
  }
}

const groupInputs = [...document.querySelectorAll('input[name="group"]')];
const selectedGroups = () => groupInputs.filter((input) => input.checked).map((input) => input.value);
const preferences = readPreferences();
const customExtensions = Object.fromEntries(groupInputs.map(({ value }) => {
  const stored = preferences.customExtensions?.[value];
  return [value, Array.isArray(stored) ? [...new Set(stored.filter(validCustomExtension))].slice(0, 20) : []];
}));
let builtInExtensions = null;

function validCustomExtension(extension) {
  return typeof extension === "string" && /^[a-z0-9]{1,12}$/.test(extension) && extension !== "pdf";
}

function savePreferences() {
  localStorage.setItem("workspace-preferences", JSON.stringify({
    collapsed: el("shell").classList.contains("collapsed"),
    groups: selectedGroups(), firstHit: el("first-hit").checked, customExtensions,
  }));
}

function renderExtensionLists() {
  for (const { value: group } of groupInputs) {
    const builtIn = builtInExtensions[group];
    const custom = customExtensions[group].filter((extension) => !builtIn.includes(extension));
    const list = el("extensions-" + group);
    list.replaceChildren(...builtIn.map((extension) => node("span", "." + extension, "extension-chip")));
    for (const extension of custom) {
      const button = node("button", "." + extension + " ×", "extension-chip custom-extension");
      button.type = "button";
      button.id = "custom-" + group + "-" + extension;
      button.setAttribute("aria-label", "Remove custom extension ." + extension + " from " + group);
      button.addEventListener("click", () => {
        customExtensions[group] = customExtensions[group].filter((item) => item !== extension);
        savePreferences();
        renderExtensionLists();
        el("extension-input").focus();
        el("extension-status").textContent = "Removed ." + extension + ".";
      });
      list.append(button);
    }
  }
}

el("extension-form").addEventListener("submit", (event) => {
  event.preventDefault();
  if (!builtInExtensions) return;
  const input = el("extension-input");
  const message = el("extension-status");
  const group = el("extension-group").value;
  const requested = input.value.trim().split(/[\s,]+/).filter(Boolean)
    .map((item) => item.replace(/^\./, "").toLowerCase());
  if (!requested.length || !requested.every(validCustomExtension)) {
    message.textContent = "Use 1 to 12 letters or numbers per extension. PDF is reserved for the source document.";
    return;
  }
  const additions = [...new Set(requested)].filter((extension) =>
    !builtInExtensions[group].includes(extension) && !customExtensions[group].includes(extension));
  if (customExtensions[group].length + additions.length > 20) {
    message.textContent = "Use at most 20 custom extensions per category.";
    return;
  }
  if (!additions.length) {
    message.textContent = "Those extensions are already in this category.";
    return;
  }
  customExtensions[group].push(...additions);
  savePreferences();
  renderExtensionLists();
  message.textContent = "Added " + additions.map((extension) => "." + extension).join(", ") +
    (selectedGroups().includes(group) ? "." : ". Enable this category to include them in scans.");
  input.value = "";
  input.focus();
});

function setCollapsed(collapsed) {
  el("shell").classList.toggle("collapsed", collapsed);
  const label = collapsed ? "Expand sidebar" : "Collapse sidebar";
  el("collapse").setAttribute("aria-expanded", String(!collapsed));
  el("collapse").setAttribute("aria-label", label);
  el("collapse").title = label;
  requestPaneSync();
}


async function importLinks(command, args, preferredUrl = null) {
  const result = await invoke(command, args);
  el("filter").value = "";
  el("status-filter").value = "all";
  await refresh(preferredUrl ?? (command === "import_page" ? state.browserPreview : null));
  showTab("preview");
  showPage("desk");
  if (command === "import_page") {
    const added = result.added + (result.added === 1 ? " PDF" : " PDFs");
    status("Added " + added + " from this results page · " + result.existing + " already saved. For more, return to DOJ Browser and go to the next results page.");
  } else {
    status(result.added + " added · " + result.existing + " already saved.");
  }
}

document.addEventListener("click", (event) => {
  const button = event.target.closest("button");
  if (button?.dataset.page) showPage(button.dataset.page);
  if (button?.dataset.tab) showTab(button.dataset.tab, true);
});
el("record-tabs").addEventListener("keydown", (event) => {
  const index = tabs.indexOf(state.tab);
  const next = { ArrowLeft: (index + 2) % 3, ArrowRight: (index + 1) % 3, Home: 0, End: 2 };
  if (Object.hasOwn(next, event.key)) {
    event.preventDefault();
    showTab(tabs[next[event.key]], true);
  }
});
el("collapse").addEventListener("click", () => {
  setCollapsed(!el("shell").classList.contains("collapsed"));
  savePreferences();
});
el("add-pdfs").addEventListener("click", () => showPage("add"));
for (const button of document.querySelectorAll("[data-browser-action]")) {
  button.addEventListener("click", () => {
    if (!state.busy) invoke?.("browser_navigation", { action: button.dataset.browserAction })
      .catch((error) => status(String(error), true));
  });
}
el("import-page").addEventListener("click", () => action(() => importLinks("import_page"), "Importing PDF links from this results page…"));
for (const id of ["filter", "status-filter"]) el(id).addEventListener("input", () => {
  renderCollection({ selectionChanged: true });
  renderRecord();
  updateControls();
  requestPaneSync();
});
el("import-form").addEventListener("submit", (event) => {
  event.preventDefault();
  action(async () => {
    await importLinks("import_text", { text: el("links").value });
    el("links").value = "";
    el("file").value = "";
  });
});
el("file").addEventListener("change", async () => {
  const file = el("file").files[0];
  if (!file) return;
  try {
    if (file.size > 4_000_000) throw new Error("Choose a file of 4 MB or less.");
    el("links").value = await file.text();
  } catch (error) {
    status(error.message, true);
  }
});
el("open-source").addEventListener("click", () => {
  const url = previewUrl();
  if (url) openLink(url);
});
el("save-preview").addEventListener("click", () => {
  const url = state.browserPreview;
  if (url) action(() => importLinks("import_text", { text: url }, url), "Saving the selected DOJ PDF…");
});
el("summary").addEventListener("input", () => {
  const record = selectedRecord();
  if (!record) return;
  if (record.summary === el("summary").value) state.drafts.delete(record.id);
  else state.drafts.set(record.id, el("summary").value);
});
el("summary-form").addEventListener("submit", (event) => {
  event.preventDefault();
  const id = state.selected;
  const summary = el("summary").value;
  action(async () => {
    await invoke("save_summary", { id, summary });
    if (state.drafts.get(id) === summary) state.drafts.delete(id);
    await refresh();
    status("Summary saved.");
  });
});
el("pdf-has-content").addEventListener("change", (event) => {
  const record = selectedRecord();
  if (!record) return;
  const verified = event.currentTarget.checked;
  action(async () => {
    await invoke("set_pdf_verified", { id: record.id, verified });
    record.verified_pdf = verified;
    await refresh();
    status(filename(record.url) + (verified ? " · Media scan skipped" : " · Media scan available"));
  });
});
el("scan").addEventListener("click", () => {
  const record = selectedRecord();
  if (!record || record.verified_pdf) return;
  action(async () => {
    state.scanning = record.id;
    renderCollection();
    renderRecord();
    try {
      const progress = new window.__TAURI__.core.Channel();
      progress.onmessage = ({ checked, total }) => {
        status(filename(record.url) + " · " + checked + " / " + total + " alternate extensions checked");
      };
      await invoke("scan_record", { id: record.id, groups: selectedGroups(), customExtensions, firstHit: el("first-hit").checked, progress });
    } finally {
      state.scanning = null;
      await refresh();
    }
    status(filename(record.url) + " · " + recordById(record.id).last_scan);
  }, "Scanning " + filename(record.url) + " through the open DOJ browser…");
});

if (Array.isArray(preferences.groups)) {
  for (const input of groupInputs) input.checked = preferences.groups.includes(input.value);
}
if (typeof preferences.firstHit === "boolean") el("first-hit").checked = preferences.firstHit;
for (const input of [...groupInputs, el("first-hit")]) input.addEventListener("change", savePreferences);

action(async () => {
  await listen("doj-page", ({ payload }) => {
    const browser = el("browser-state");
    browser.dataset.ready = "true";
    browser.lastElementChild.textContent = "DOJ browser open";
    el("browser-address").lastElementChild.textContent = "justice.gov" + payload;
    el("browser-address").title = "www.justice.gov" + payload;
    state.browserReady = true;
    el("browser-placeholder").hidden = true;
    updateControls();
  });
  await listen("doj-preview", ({ payload }) => {
    try {
      const url = new URL(payload);
      if (url.origin !== "https://www.justice.gov" || !url.pathname.startsWith("/epstein/files/") ||
          !url.pathname.toLowerCase().endsWith(".pdf")) return;
      state.browserPreview = url.href;
      if (state.page === "browser") showPage("browser");
    } catch {
      status("The selected DOJ link could not be previewed.", true);
    }
  });
  const observer = new ResizeObserver(requestPaneSync);
  observer.observe(el("doj-host"));
  observer.observe(el("pdf-host"));
  window.addEventListener("resize", requestPaneSync);
  setCollapsed(Boolean(preferences.collapsed));
  await refresh();
  builtInExtensions = await invoke("get_extension_groups");
  renderExtensionLists();
  el("extension-add").disabled = false;
});
