use regex::Regex;
use std::sync::LazyLock;
use tauri::Url;

pub const DOJ: &str = "https://www.justice.gov";

static FILE_PATH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^/epstein/files/DataSet%20[0-9]+/[a-z0-9._-]+\.[a-z0-9]+$").unwrap()
});
static PDF_TEXT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)https://www\.justice\.gov/epstein/files/DataSet(?:%20| )[0-9]+/[a-z0-9._-]+\.pdf\b",
    )
    .unwrap()
});

pub fn is_doj(url: &Url) -> bool {
    url.origin().ascii_serialization() == DOJ
        && url.username().is_empty()
        && url.password().is_none()
}

pub fn file_url(raw: &str) -> Option<Url> {
    let mut url = Url::parse(raw).ok()?;
    if !is_doj(&url) || !FILE_PATH.is_match(url.path()) {
        return None;
    }
    url.set_query(None);
    url.set_fragment(None);
    Some(url)
}

pub fn pdf_url(raw: &str) -> Option<Url> {
    file_url(raw).filter(|url| url.path().to_ascii_lowercase().ends_with(".pdf"))
}

pub fn extract(text: &str) -> Vec<String> {
    PDF_TEXT
        .find_iter(text)
        .filter(|m| {
            let tail = &text[m.end()..];
            !tail.starts_with(['/', '%', '-', '_'])
                && !tail
                    .strip_prefix('.')
                    .and_then(|s| s.chars().next())
                    .is_some_and(|next| next.is_ascii_alphanumeric())
        })
        .map(|m| m.as_str().to_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_reported_datasets_and_ignores_bare_names() {
        let text = "EFTA00003212.pdf https://www.justice.gov/epstein/files/DataSet 2/EFTA00003212.pdf\nhttps://www.justice.gov/epstein/files/DataSet%208/EFTA00010707.pdf";
        let urls: Vec<_> = extract(text)
            .iter()
            .filter_map(|url| pdf_url(url))
            .collect();
        assert_eq!(urls.len(), 2);
        assert!(urls[0].path().contains("/DataSet%202/"));
        assert!(urls[1].path().contains("/DataSet%208/"));
        assert!(pdf_url(
            "https://www.justice.gov.example/epstein/files/DataSet%202/EFTA00003212.pdf"
        )
        .is_none());
        assert!(
            extract("https://www.justice.gov/epstein/files/DataSet%202/file.pdf.exe").is_empty()
        );
    }
}
