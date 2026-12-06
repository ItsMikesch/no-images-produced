use base64::{engine::general_purpose::STANDARD, Engine};
use lopdf::{content::Content, Document, LoadOptions};

use crate::scan::Outcome;

const PDF_LIMIT: usize = 256 * 1024;
const DECODE_LIMIT: usize = 4 * 1024 * 1024;

pub fn classify(encoded: &str, filename: &str) -> Outcome {
    inspect(encoded, filename).unwrap_or(Outcome::Pdf)
}

fn inspect(encoded: &str, filename: &str) -> Option<Outcome> {
    if encoded.len() > 4 * PDF_LIMIT.div_ceil(3) {
        return None;
    }
    let bytes = STANDARD.decode(encoded).ok()?;
    if bytes.len() > PDF_LIMIT {
        return None;
    }
    let options = LoadOptions::with_max_decompressed_size(DECODE_LIMIT);
    let doc = Document::load_mem_with_options(&bytes, options).ok()?;
    if doc.is_encrypted() {
        return None;
    }
    let pages = doc.get_pages();
    let (&first, &page) = pages.first_key_value()?;
    let text = doc.extract_text_with_limit(&[first], DECODE_LIMIT).ok()?;
    if text.trim().is_empty() {
        return None;
    }
    if pages.len() == 1 && is_notice(&text, filename) {
        let content = doc.get_page_content_with_limit(page, DECODE_LIMIT).ok()?;
        let operations = Content::decode_strict(&content).ok()?.operations;
        // A page with forms or images may contain content beyond its text layer.
        if operations
            .iter()
            .any(|op| matches!(op.operator.as_str(), "Do" | "BI" | "sh"))
        {
            return None;
        }
        return Some(Outcome::PdfNotice);
    }
    Some(Outcome::PdfText)
}

fn is_notice(text: &str, filename: &str) -> bool {
    let mut words: Vec<_> = text.split_whitespace().collect();
    let id = filename
        .rsplit_once('.')
        .map(|(id, _)| id)
        .unwrap_or(filename);
    let id = id.to_ascii_uppercase();
    if id.starts_with("EFTA") && id.len() == 12 && id[4..].bytes().all(|byte| byte.is_ascii_digit())
    {
        if words
            .first()
            .is_some_and(|word| word.eq_ignore_ascii_case(&id))
        {
            words.remove(0);
        } else if words
            .last()
            .is_some_and(|word| word.eq_ignore_ascii_case(&id))
        {
            words.pop();
        }
    }
    words.join(" ").eq_ignore_ascii_case("No Images Produced")
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{content::Operation, dictionary, Object, Stream};

    fn pdf(text: &str, page_count: usize) -> String {
        let mut doc = Document::with_version("1.5");
        let pages = doc.new_object_id();
        let font = doc.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
            "Encoding" => "WinAnsiEncoding",
        });
        let resources = doc.add_object(dictionary! { "Font" => dictionary! { "F1" => font } });
        let data = Content {
            operations: vec![
                Operation::new("BT", vec![]),
                Operation::new("Tf", vec!["F1".into(), 14.into()]),
                Operation::new("Tj", vec![Object::string_literal(text)]),
                Operation::new("ET", vec![]),
            ],
        }
        .encode()
        .unwrap();
        let contents = doc.add_object(Stream::new(dictionary! {}, data));
        let kids = (0..page_count)
            .map(|_| {
                Object::from(doc.add_object(dictionary! {
                    "Type" => "Page", "Parent" => pages, "Contents" => contents,
                }))
            })
            .collect::<Vec<_>>();
        doc.objects.insert(pages, Object::from(dictionary! {
            "Type" => "Pages", "Kids" => kids, "Count" => page_count as i64,
            "Resources" => resources, "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        }));
        let root = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        doc.trailer.set("Root", root);
        doc.compress();
        let mut bytes = Vec::new();
        doc.save_to(&mut bytes).unwrap();
        STANDARD.encode(bytes)
    }

    #[test]
    fn distinguishes_compressed_notice_from_documents_and_unreadable_text() {
        let filename = "EFTA00001234.pdf";
        for (text, pages, expected) in [
            ("No Images Produced", 1, Outcome::PdfNotice),
            ("No Images Produced EFTA00001234", 1, Outcome::PdfNotice),
            ("No Images Produced EFTA00004321", 1, Outcome::PdfText),
            ("Email quoting No Images Produced", 1, Outcome::PdfText),
            ("No Images Produced", 2, Outcome::PdfText),
            ("", 1, Outcome::Pdf),
        ] {
            assert!(
                classify(&pdf(text, pages), filename) == expected,
                "{text} / {pages}"
            );
        }
        assert!(classify("invalid", filename) == Outcome::Pdf);
    }
}
