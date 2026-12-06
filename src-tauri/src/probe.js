if (location.origin !== "https://www.justice.gov" ||
    !/^\/epstein(?:\/|$)/.test(location.pathname) ||
    location.pathname.startsWith("/epstein/files/")) return false;

window.__nipProbeResult = null;
const checkPdf = new URL(url).pathname.toLowerCase().endsWith(".pdf");
const pdfLimit = 256 * 1024;
const controller = new AbortController();
const timeout = setTimeout(() => controller.abort(), 12000);
const request = (method, headers) => fetch(url, {
  method,
  headers,
  redirect: "manual",
  credentials: "same-origin",
  signal: controller.signal,
});
const metadata = (response) => ({
  status: response.status,
  mime: (response.headers.get("content-type") || "").toLowerCase(),
  blocked: response.type === "opaqueredirect" || (response.status >= 300 && response.status < 400),
  attachment: /^attachment\b/i.test(response.headers.get("content-disposition") || ""),
  empty: response.headers.get("content-length") === "0",
  pdf: false,
});

(async () => {
  try {
    let response = await request("HEAD");
    let result = metadata(response);
    if (!result.blocked && ([405, 501].includes(result.status) ||
        (checkPdf && response.ok) ||
        (result.status === 200 && (!result.mime || result.mime.startsWith("text/html"))))) {
      const limit = checkPdf ? pdfLimit : 2048;
      response = await request("GET", { Range: "bytes=0-" + (limit - 1) });
      result = metadata(response);
      if (response.body && response.ok && (checkPdf || result.mime.startsWith("text/html"))) {
        const reader = response.body.getReader();
        try {
          const bytes = new Uint8Array(limit);
          let length = 0;
          let complete = false;
          while (length <= limit) {
            const { done, value } = await reader.read();
            if (done) {
              complete = true;
              break;
            }
            const chunk = value.subarray(0, limit - length);
            bytes.set(chunk, length);
            length += chunk.length;
            if (chunk.length < value.length) break;
            if (!checkPdf && length === limit) break;
            if (checkPdf && length >= 2048 &&
                !/%PDF-\d\.\d(?:\r|\n)/.test(new TextDecoder().decode(bytes.subarray(0, 1032)))) break;
          }
          const snippet = new TextDecoder().decode(bytes.subarray(0, Math.min(length, 2048)));
          const html = result.mime.startsWith("text/html") || /^\s*<(?:!doctype html|html\b)/i.test(snippet);
          if (html) {
            result.mime = "text/html";
            result.blocked ||= /\/_sec\/verify|\/age-verify|bm-verify|access denied|queue-it/i.test(snippet);
          } else if (checkPdf) {
            result.pdf = /%PDF-\d\.\d(?:\r|\n)/.test(snippet.slice(0, 1032));
            const range = /^bytes 0-(\d+)\/(\d+)$/.exec(response.headers.get("content-range") || "");
            const wholeFile = response.status === 200 ||
              (range && Number(range[1]) + 1 === length && Number(range[2]) === length);
            if (result.pdf && complete && wholeFile) {
              let binary = "";
              for (let offset = 0; offset < length; offset += 8192) {
                binary += String.fromCharCode(...bytes.subarray(offset, Math.min(offset + 8192, length)));
              }
              result.pdf_bytes = btoa(binary);
            }
          }
        } finally {
          void reader.cancel().catch(() => {});
        }
      } else if (response.body) {
        void response.body.cancel().catch(() => {});
      }
    }
    window.__nipProbeResult = result;
  } catch {
    window.__nipProbeResult = { status: 0, mime: "", blocked: false, attachment: false, empty: false, pdf: false };
  } finally {
    clearTimeout(timeout);
  }
})();
return true;
