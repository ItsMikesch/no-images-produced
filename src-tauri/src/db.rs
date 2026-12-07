use rusqlite::{params, Connection};
use serde::Serialize;
use std::{collections::HashSet, path::Path};

use crate::{
    scan::{Attempt, Outcome},
    urls::pdf_url,
};

pub fn connect(path: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "
        PRAGMA foreign_keys = ON;
        PRAGMA journal_mode = WAL;
        CREATE TABLE IF NOT EXISTS records (
            id INTEGER PRIMARY KEY,
            url TEXT NOT NULL UNIQUE,
            summary TEXT NOT NULL DEFAULT ''
        );
        CREATE TABLE IF NOT EXISTS activity (
            id INTEGER PRIMARY KEY,
            record_id INTEGER REFERENCES records(id),
            kind TEXT NOT NULL,
            detail TEXT NOT NULL,
            at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
        );
        CREATE TABLE IF NOT EXISTS verified_pdfs (
            record_id INTEGER PRIMARY KEY REFERENCES records(id) ON DELETE CASCADE
        );
        CREATE TABLE IF NOT EXISTS favorite_pdfs (
            record_id INTEGER PRIMARY KEY REFERENCES records(id) ON DELETE CASCADE
        );
        CREATE TABLE IF NOT EXISTS attempts (
            id INTEGER PRIMARY KEY,
            run_id INTEGER NOT NULL REFERENCES activity(id),
            url TEXT NOT NULL,
            outcome TEXT NOT NULL,
            status INTEGER NOT NULL,
            mime TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS attempts_by_run ON attempts(run_id);
        CREATE INDEX IF NOT EXISTS activity_by_record ON activity(record_id, id);
    ",
    )?;
    Ok(conn)
}

fn db_error(error: rusqlite::Error) -> String {
    format!("Database error: {error}")
}

#[derive(Serialize)]
pub struct Import {
    added: usize,
    existing: usize,
}

pub fn import(conn: &mut Connection, links: Vec<String>, source: &str) -> Result<Import, String> {
    let mut seen = HashSet::new();
    let urls: Vec<_> = links
        .iter()
        .filter_map(|raw| pdf_url(raw))
        .map(String::from)
        .filter(|url| seen.insert(url.clone()))
        .collect();
    if urls.is_empty() {
        return Err("No DOJ PDF links found. From the DOJ browser, wait until search results are visible before importing.".into());
    }
    let tx = conn.transaction().map_err(db_error)?;
    let mut added = 0;
    for url in &urls {
        added += tx
            .execute("INSERT OR IGNORE INTO records(url) VALUES (?1)", [url])
            .map_err(db_error)?;
    }
    let existing = urls.len() - added;
    tx.execute(
        "INSERT INTO activity(kind, detail) VALUES ('Import', ?1)",
        [format!("{source}: {added} added, {existing} already saved")],
    )
    .map_err(db_error)?;
    tx.commit().map_err(db_error)?;
    Ok(Import { added, existing })
}

#[derive(Serialize)]
struct Record {
    id: i64,
    url: String,
    summary: String,
    last_scan: Option<String>,
    verified_pdf: bool,
    favorite: bool,
}

#[derive(Serialize)]
struct Activity {
    id: i64,
    record_id: Option<i64>,
    kind: String,
    detail: String,
    at: String,
}

#[derive(Serialize)]
struct SavedAttempt {
    run_id: i64,
    record_id: i64,
    url: String,
    outcome: String,
    status: u16,
    mime: String,
}

#[derive(Serialize)]
pub struct Library {
    records: Vec<Record>,
    activity: Vec<Activity>,
    attempts: Vec<SavedAttempt>,
}

pub fn load(conn: &Connection) -> Result<Library, String> {
    let mut records = conn
        .prepare(
            "SELECT id, url, summary,
        (SELECT detail FROM activity WHERE record_id = records.id AND kind = 'Scan' ORDER BY id DESC LIMIT 1),
        EXISTS(SELECT 1 FROM verified_pdfs WHERE record_id = records.id),
        EXISTS(SELECT 1 FROM favorite_pdfs WHERE record_id = records.id)
        FROM records ORDER BY id DESC",
        )
        .map_err(db_error)?;
    let records = records
        .query_map([], |row| {
            Ok(Record {
                id: row.get(0)?,
                url: row.get(1)?,
                summary: row.get(2)?,
                last_scan: row.get(3)?,
                verified_pdf: row.get(4)?,
                favorite: row.get(5)?,
            })
        })
        .map_err(db_error)?
        .collect::<Result<_, _>>()
        .map_err(db_error)?;

    let mut activity = conn
        .prepare("SELECT id, record_id, kind, detail, at FROM activity ORDER BY id DESC")
        .map_err(db_error)?;
    let activity = activity
        .query_map([], |row| {
            Ok(Activity {
                id: row.get(0)?,
                record_id: row.get(1)?,
                kind: row.get(2)?,
                detail: row.get(3)?,
                at: row.get(4)?,
            })
        })
        .map_err(db_error)?
        .collect::<Result<_, _>>()
        .map_err(db_error)?;

    let mut attempts = conn
        .prepare(
            "SELECT a.run_id, r.record_id, a.url, a.outcome, a.status, a.mime
        FROM attempts a JOIN activity r ON r.id = a.run_id ORDER BY a.run_id DESC, a.id",
        )
        .map_err(db_error)?;
    let attempts = attempts
        .query_map([], |row| {
            Ok(SavedAttempt {
                run_id: row.get(0)?,
                record_id: row.get(1)?,
                url: row.get(2)?,
                outcome: row.get(3)?,
                status: row.get(4)?,
                mime: row.get(5)?,
            })
        })
        .map_err(db_error)?
        .collect::<Result<_, _>>()
        .map_err(db_error)?;
    Ok(Library {
        records,
        activity,
        attempts,
    })
}

pub fn source_for_scan(conn: &Connection, id: i64) -> Result<String, String> {
    let (url, has_content): (String, bool) = conn
        .query_row(
            "SELECT url, EXISTS(SELECT 1 FROM verified_pdfs WHERE record_id = records.id)
         FROM records WHERE id = ?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(db_error)?;
    if has_content {
        return Err(
            "Media scan skipped. Turn off No media scan needed to scan this record.".into(),
        );
    }
    Ok(url)
}

pub fn set_pdf_verified(conn: &Connection, id: i64, verified: bool) -> Result<(), String> {
    let sql = if verified {
        "INSERT INTO verified_pdfs(record_id) VALUES (?1) ON CONFLICT(record_id) DO NOTHING"
    } else {
        "DELETE FROM verified_pdfs WHERE record_id = ?1"
    };
    conn.execute(sql, [id]).map_err(db_error)?;
    Ok(())
}

pub fn set_pdf_favorite(conn: &Connection, id: i64, favorite: bool) -> Result<(), String> {
    let sql = if favorite {
        "INSERT INTO favorite_pdfs(record_id) VALUES (?1) ON CONFLICT(record_id) DO NOTHING"
    } else {
        "DELETE FROM favorite_pdfs WHERE record_id = ?1"
    };
    conn.execute(sql, [id]).map_err(db_error)?;
    Ok(())
}

pub fn save_summary(conn: &Connection, id: i64, summary: &str) -> Result<(), String> {
    if summary.len() > 100_000 {
        return Err("Summary must be under 100 KB.".into());
    }
    let rows = conn
        .execute(
            "UPDATE records SET summary = ?1 WHERE id = ?2",
            params![summary, id],
        )
        .map_err(db_error)?;
    if rows == 0 {
        return Err("Record no longer exists.".into());
    }
    Ok(())
}

pub fn save_scan(
    conn: &mut Connection,
    id: i64,
    detail: String,
    attempts: &[Attempt],
) -> Result<(), String> {
    save_run(conn, id, "Scan", &detail, attempts)
}

fn save_run(
    conn: &mut Connection,
    id: i64,
    kind: &str,
    detail: &str,
    attempts: &[Attempt],
) -> Result<(), String> {
    let tx = conn.transaction().map_err(db_error)?;
    tx.execute(
        "INSERT INTO activity(record_id, kind, detail) VALUES (?1, ?2, ?3)",
        params![id, kind, detail],
    )
    .map_err(db_error)?;
    let run = tx.last_insert_rowid();
    for attempt in attempts {
        tx.execute(
            "INSERT INTO attempts(run_id, url, outcome, status, mime) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                run,
                attempt.url,
                Outcome::label(attempt.outcome),
                attempt.status,
                attempt.mime
            ],
        )
        .map_err(db_error)?;
    }
    tx.commit().map_err(db_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reopening_preserves_summary_and_scan_history_across_imports() {
        let path = std::env::temp_dir().join(format!(
            "nip-test-{}-{}.sqlite3",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let pdf = "https://www.justice.gov/epstein/files/DataSet%202/EFTA00003212.pdf";
        {
            let mut conn = connect(&path).unwrap();
            assert_eq!(
                import(&mut conn, vec![pdf.into()], "Test").unwrap().added,
                1
            );
            let id = load(&conn).unwrap().records[0].id;
            save_summary(&conn, id, "Dataset checked").unwrap();
            assert!(!load(&conn).unwrap().records[0].verified_pdf);
            assert_eq!(source_for_scan(&conn, id).unwrap(), pdf);
            set_pdf_verified(&conn, id, true).unwrap();
            set_pdf_verified(&conn, id, true).unwrap();
            assert!(!load(&conn).unwrap().records[0].favorite);
            set_pdf_favorite(&conn, id, true).unwrap();
            set_pdf_favorite(&conn, id, true).unwrap();
            save_scan(
                &mut conn,
                id,
                "1 verified / 1 checked".into(),
                &[Attempt {
                    url: pdf.replace(".pdf", ".avi"),
                    outcome: Outcome::Found,
                    status: 200,
                    mime: "video/x-msvideo".into(),
                }],
            )
            .unwrap();
            save_run(
                &mut conn,
                id,
                "PDF check",
                "PDF confirmed",
                &[Attempt {
                    url: pdf.into(),
                    outcome: Outcome::Pdf,
                    status: 206,
                    mime: "application/pdf".into(),
                }],
            )
            .unwrap();
        }
        {
            let mut conn = connect(&path).unwrap();
            assert_eq!(
                import(&mut conn, vec![pdf.into()], "Test")
                    .unwrap()
                    .existing,
                1
            );
            let library = load(&conn).unwrap();
            assert_eq!(library.records[0].summary, "Dataset checked");
            assert!(library.records[0].verified_pdf);
            assert!(source_for_scan(&conn, library.records[0].id)
                .unwrap_err()
                .contains("Media scan skipped"));
            assert!(library.records[0].favorite);
            assert_eq!(library.attempts[0].status, 206);
            assert_eq!(library.attempts[0].outcome, "PDF confirmed");
            assert_eq!(library.attempts[1].status, 200);
            assert_eq!(
                library.records[0].last_scan.as_deref(),
                Some("1 verified / 1 checked")
            );
            assert_eq!(library.activity.len(), 4);
            set_pdf_verified(&conn, library.records[0].id, false).unwrap();
            assert!(!load(&conn).unwrap().records[0].verified_pdf);
            assert_eq!(source_for_scan(&conn, library.records[0].id).unwrap(), pdf);
            set_pdf_favorite(&conn, library.records[0].id, false).unwrap();
            assert!(!load(&conn).unwrap().records[0].favorite);
        }
        std::fs::remove_file(path).unwrap();
    }
}
