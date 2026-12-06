use std::{
    collections::{BTreeMap, HashSet},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Url, Webview};

use crate::{browser, urls::pdf_url};

const GROUPS: &[(&str, &[&str])] = &[
    (
        "video",
        &[
            "mp4", "mov", "avi", "mkv", "mpeg", "mpg", "wmv", "m4v", "xvid", "webm", "asf", "3gp",
            "3g2", "m2ts", "mts", "ts", "vob", "flv", "m2v", "dv", "ogv",
        ],
    ),
    (
        "image",
        &[
            "jpg", "jpeg", "png", "gif", "webp", "tif", "tiff", "bmp", "heic", "heif", "avif",
            "jpe", "jfif", "jp2", "ico", "dng", "cr2", "nef",
        ],
    ),
    (
        "audio",
        &[
            "mp3", "wav", "aac", "ogg", "flac", "m4a", "aif", "aiff", "wma", "opus", "amr", "ac3",
            "au",
        ],
    ),
    ("misc", &["bin", "dat", "raw", "zip", "7z", "rar"]),
];

pub type CustomExtensions = BTreeMap<String, Vec<String>>;
const MAX_CUSTOM_PER_GROUP: usize = 20;

pub fn extension_groups() -> BTreeMap<&'static str, &'static [&'static str]> {
    GROUPS.iter().copied().collect()
}

pub fn extensions(groups: &[String], custom: &CustomExtensions) -> Result<Vec<String>, String> {
    let mut extensions = Vec::new();
    let mut seen = HashSet::new();
    for &(name, built_in) in GROUPS {
        if !groups.iter().any(|group| group == name) {
            continue;
        }
        for &extension in built_in {
            if seen.insert(extension.to_owned()) {
                extensions.push(extension.to_owned());
            }
        }
        if let Some(items) = custom.get(name) {
            if items.len() > MAX_CUSTOM_PER_GROUP {
                return Err(format!(
                    "Use at most {MAX_CUSTOM_PER_GROUP} custom extensions per category."
                ));
            }
            for item in items {
                let item = item.trim();
                let extension = item.strip_prefix('.').unwrap_or(item).to_ascii_lowercase();
                if extension.is_empty()
                    || extension.len() > 12
                    || !extension.bytes().all(|byte| byte.is_ascii_alphanumeric())
                    || extension == "pdf"
                {
                    return Err("Use 1 to 12 letters or numbers per extension. PDF is reserved for the source document.".into());
                }
                if seen.insert(extension.clone()) {
                    extensions.push(extension);
                }
            }
        }
    }
    if extensions.is_empty() {
        return Err("Choose at least one extension group.".into());
    }
    Ok(extensions)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Found,
    Pdf,
    PdfNotice,
    PdfText,
    Missing,
    Blocked,
    Placeholder,
    Unconfirmed,
}

impl Outcome {
    pub fn label(self) -> &'static str {
        match self {
            Self::Found => "Verified",
            Self::Pdf => "PDF confirmed",
            Self::PdfNotice => "No Images Produced notice",
            Self::PdfText => "Document text found",
            Self::Missing => "Not found",
            Self::Blocked => "Blocked",
            Self::Placeholder => "HTML placeholder",
            Self::Unconfirmed => "Unconfirmed",
        }
    }
}

pub struct Attempt {
    pub url: String,
    pub outcome: Outcome,
    pub status: u16,
    pub mime: String,
}

#[derive(Clone, Serialize)]
pub struct Progress {
    checked: usize,
    total: usize,
}

#[derive(Deserialize)]
struct Response {
    status: u16,
    mime: String,
    blocked: bool,
    attachment: bool,
    empty: bool,
    pdf: bool,
    pdf_bytes: Option<String>,
}

fn classify(response: &Response, extension: &str) -> Outcome {
    if response.blocked || matches!(response.status, 401 | 403 | 429 | 503) {
        return Outcome::Blocked;
    }
    if matches!(response.status, 404 | 410) {
        return Outcome::Missing;
    }
    if !matches!(response.status, 200 | 206) || response.empty {
        return Outcome::Unconfirmed;
    }
    let mime = response.mime.split(';').next().unwrap_or("").trim();
    if matches!(mime, "text/html" | "application/xhtml+xml") {
        return Outcome::Placeholder;
    }
    if extension == "pdf" {
        return if response.pdf || mime == "application/pdf" {
            Outcome::Pdf
        } else {
            Outcome::Unconfirmed
        };
    }
    let media = ["video/", "image/", "audio/"]
        .iter()
        .any(|prefix| mime.starts_with(prefix));
    let archive = matches!(
        (extension, mime),
        ("zip", "application/zip" | "application/x-zip-compressed")
            | ("7z", "application/x-7z-compressed")
            | (
                "rar",
                "application/vnd.rar" | "application/x-rar-compressed"
            )
    );
    if media || archive || (response.attachment && mime == "application/octet-stream") {
        Outcome::Found
    } else {
        Outcome::Unconfirmed
    }
}

async fn probe(window: &Webview, url: &Url) -> Result<Response, String> {
    let url = serde_json::to_string(url.as_str()).unwrap();
    let script = format!("(url => {{ {} }})({url})", include_str!("probe.js"));
    let started: bool = browser::evaluate(window, &script).await?;
    if !started {
        return Err("Return to the DOJ results page before scanning.".into());
    }
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(250)).await;
        let result =
            browser::evaluate::<Option<Response>>(window, "window.__nipProbeResult ?? null")
                .await?;
        if let Some(result) = result {
            return Ok(result);
        }
    }
    Err("The DOJ probe timed out.".into())
}

async fn classify_source(response: &mut Response, url: &Url) -> Outcome {
    let outcome = classify(response, "pdf");
    if outcome != Outcome::Pdf {
        return outcome;
    }
    let Some(bytes) = response.pdf_bytes.take() else {
        return outcome;
    };
    let filename = url.path().rsplit('/').next().unwrap_or("").to_owned();
    tauri::async_runtime::spawn_blocking(move || crate::pdf_notice::classify(&bytes, &filename))
        .await
        .unwrap_or(Outcome::Pdf)
}

pub async fn run(
    app: &AppHandle,
    source: &str,
    extensions: Vec<String>,
    first_hit: bool,
    progress: tauri::ipc::Channel<Progress>,
) -> (String, Vec<Attempt>) {
    let Some(source) = pdf_url(source) else {
        return ("Invalid PDF source.".into(), vec![]);
    };
    let window = match browser::session(app) {
        Ok(window) => window,
        Err(error) => return (error, vec![]),
    };
    let path = source.path().rsplit_once('.').unwrap().0;
    let mut attempts = Vec::new();
    let mut interruption = None;
    let total = extensions.len();
    // Check the original separately. Only alternate media can end a first-hit scan.
    for (checked, extension) in std::iter::once("pdf")
        .chain(extensions.iter().map(String::as_str))
        .enumerate()
    {
        let mut candidate = source.clone();
        if extension != "pdf" {
            candidate.set_path(&format!("{path}.{extension}"));
        }
        let mut response = match probe(&window, &candidate).await {
            Ok(response) => response,
            Err(error) => {
                attempts.push(Attempt {
                    url: candidate.into(),
                    outcome: Outcome::Unconfirmed,
                    status: 0,
                    mime: String::new(),
                });
                interruption = Some(error);
                break;
            }
        };
        let outcome = if extension == "pdf" {
            classify_source(&mut response, &candidate).await
        } else {
            classify(&response, extension)
        };
        attempts.push(Attempt {
            url: candidate.into(),
            outcome,
            status: response.status,
            mime: response.mime,
        });
        let _ = progress.send(Progress { checked, total });
        if response.status == 0 {
            interruption = Some("Request failed or timed out.".into());
            break;
        }
        if outcome == Outcome::Blocked {
            interruption = Some(
                "DOJ blocked or redirected the request. Check the DOJ browser before retrying."
                    .into(),
            );
            break;
        }
        if first_hit && outcome == Outcome::Found {
            break;
        }
        tokio::time::sleep(Duration::from_millis(450)).await;
    }
    let count = attempts
        .iter()
        .filter(|attempt| attempt.outcome == Outcome::Found)
        .count();
    let checked = attempts.len().saturating_sub(1);
    let detail = match interruption {
        Some(reason) => format!("{count} verified / {checked} checked. {reason}"),
        None => format!("{count} verified / {checked} checked"),
    };
    (detail, attempts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_merge_enabled_categories_and_reject_invalid_suffixes() {
        let mut custom = CustomExtensions::from([
            ("video".into(), vec![" .RMVB ".into(), ".MP4".into()]),
            ("audio".into(), vec!["mka".into(), "rmvb".into()]),
        ]);
        let video = vec!["video".to_owned()];
        let merged = extensions(&video, &custom).unwrap();
        assert_eq!(merged.len(), extension_groups()["video"].len() + 1);
        assert_eq!(merged.last().unwrap(), "rmvb");
        let both = extensions(&["video".into(), "audio".into()], &custom).unwrap();
        assert!(both.iter().any(|extension| extension == "mka"));
        assert_eq!(
            both.iter().filter(|extension| *extension == "rmvb").count(),
            1
        );
        for invalid in [".pdf", "a/b", "..mov", "waytoolongext"] {
            custom.insert("video".into(), vec![invalid.into()]);
            assert!(extensions(&video, &custom).is_err());
        }
    }

    #[test]
    fn requires_success_and_file_evidence() {
        let mut response = Response {
            status: 404,
            mime: "video/x-msvideo".into(),
            blocked: false,
            attachment: false,
            empty: false,
            pdf: false,
            pdf_bytes: None,
        };
        assert!(classify(&response, "avi") == Outcome::Missing);
        response.status = 200;
        assert!(classify(&response, "avi") == Outcome::Found);
        response.blocked = true;
        assert!(classify(&response, "avi") == Outcome::Blocked);
        response.blocked = false;
        response.mime = "text/html".into();
        assert!(classify(&response, "avi") == Outcome::Placeholder);
        response.mime = "application/octet-stream".into();
        assert!(classify(&response, "avi") == Outcome::Unconfirmed);
    }

    #[test]
    fn source_pdf_accepts_a_pdf_response_or_signature_but_is_not_media() {
        let mut response = Response {
            status: 206,
            mime: "application/pdf".into(),
            blocked: false,
            attachment: false,
            empty: false,
            pdf: false,
            pdf_bytes: None,
        };
        assert!(classify(&response, "pdf") == Outcome::Pdf);
        response.mime = "application/octet-stream".into();
        assert!(classify(&response, "pdf") == Outcome::Unconfirmed);
        response.pdf = true;
        assert!(classify(&response, "pdf") == Outcome::Pdf);
        assert!(classify(&response, "mp4") == Outcome::Unconfirmed);
        response.mime = "text/html".into();
        assert!(classify(&response, "pdf") == Outcome::Placeholder);
        response.mime = "application/pdf".into();
        response.blocked = true;
        assert!(classify(&response, "pdf") == Outcome::Blocked);
        response.blocked = false;
        response.status = 404;
        assert!(classify(&response, "pdf") == Outcome::Missing);
    }
}
