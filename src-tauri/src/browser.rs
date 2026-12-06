use serde::{de::DeserializeOwned, Deserialize};
use std::{sync::Mutex, time::Duration};
use tauri::{
    webview::{NewWindowResponse, WebviewBuilder},
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Rect, Url, Webview, WebviewUrl,
    WebviewWindowBuilder,
};
use tokio::sync::oneshot;

use crate::urls::{file_url, is_doj, pdf_url, DOJ};

const LABEL: &str = "doj-browser";
const PREVIEW: &str = "pdf-preview";

#[derive(Deserialize)]
pub struct PaneBounds {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl PaneBounds {
    fn rect(&self) -> Rect {
        Rect {
            position: LogicalPosition::new(self.x, self.y).into(),
            size: LogicalSize::new(self.width, self.height).into(),
        }
    }
}

pub fn sync_panes(
    app: &AppHandle,
    browser: Option<PaneBounds>,
    preview: Option<PaneBounds>,
    preview_url: Option<&str>,
    change_preview: bool,
) -> Result<(), String> {
    let mut browser_view = app.get_webview(LABEL);
    if browser_view.is_none() {
        let parent = app
            .get_window("main")
            .ok_or("The workspace window is unavailable.")?;
        let navigation_app = app.clone();
        let popup_app = app.clone();
        let load_app = app.clone();
        let builder = WebviewBuilder::new(LABEL, WebviewUrl::External(library_url()))
            .on_navigation(move |url| {
                if let Some(file) = file_url(url.as_str()) {
                    route_file(&navigation_app, file);
                    return false;
                }
                is_doj(url)
            })
            .on_new_window(move |url, _| {
                if let Some(file) = file_url(url.as_str()) {
                    route_file(&popup_app, file);
                }
                NewWindowResponse::Deny
            })
            .on_page_load(move |_, payload| {
                if is_doj(payload.url()) {
                    let _ = load_app.emit_to("main", "doj-page", payload.url().path());
                }
            });
        let rect = browser.as_ref().map(PaneBounds::rect).unwrap_or(Rect {
            position: LogicalPosition::new(-4.0, -4.0).into(),
            size: LogicalSize::new(1.0, 1.0).into(),
        });
        browser_view = Some(
            parent
                .add_child(builder, rect.position, rect.size)
                .map_err(|error| error.to_string())?,
        );
    }
    place(browser_view.as_ref(), browser.as_ref())?;

    let existing = app.get_webview(PREVIEW);
    let (Some(bounds), Some(mut url)) = (preview, preview_url.and_then(pdf_url)) else {
        return place(existing.as_ref(), None);
    };
    url.set_fragment(Some("view=FitH"));
    if let Some(view) = existing {
        if change_preview {
            view.navigate(url).map_err(|error| error.to_string())?;
        }
        return place(Some(&view), Some(&bounds));
    }
    let rect = bounds.rect();
    let parent = app
        .get_window("main")
        .ok_or("The workspace window is unavailable.")?;
    let builder = WebviewBuilder::new(PREVIEW, WebviewUrl::External(url))
        .on_navigation(|url| {
            is_doj(url) && (pdf_url(url.as_str()).is_some() || url.path() == "/age-verify")
        })
        .on_new_window(|_, _| NewWindowResponse::Deny);
    parent
        .add_child(builder, rect.position, rect.size)
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn place(view: Option<&Webview>, bounds: Option<&PaneBounds>) -> Result<(), String> {
    if let Some(view) = view {
        if let Some(bounds) = bounds {
            view.set_bounds(bounds.rect())
                .map_err(|error| error.to_string())?;
            view.show().map_err(|error| error.to_string())?;
        } else {
            view.hide().map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

fn route_file(app: &AppHandle, file: Url) {
    if pdf_url(file.as_str()).is_some() {
        let _ = app.emit_to("main", "doj-preview", file.as_str());
    } else {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let _ = open_file(&app, file);
        });
    }
}

pub fn navigate(app: &AppHandle, action: &str) -> Result<(), String> {
    let view = app
        .get_webview(LABEL)
        .ok_or("The DOJ browser is still starting.")?;
    match action {
        "home" => view.navigate(library_url()),
        "reload" => view.reload(),
        "back" => view.eval("history.back()"),
        "forward" => view.eval("history.forward()"),
        _ => return Err("Unknown browser action.".into()),
    }
    .map_err(|error| error.to_string())
}

pub fn open_file(app: &AppHandle, url: Url) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("doj-file") {
        window.navigate(url).map_err(|error| error.to_string())?;
        return window.set_focus().map_err(|error| error.to_string());
    }
    WebviewWindowBuilder::new(app, "doj-file", WebviewUrl::External(url))
        .title("DOJ File")
        .inner_size(990.0, 760.0)
        .on_navigation(is_doj)
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .build()
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn library_url() -> Url {
    format!("{DOJ}/epstein").parse().unwrap()
}

pub fn session(app: &AppHandle) -> Result<Webview, String> {
    let window = app
        .get_webview(LABEL)
        .ok_or("The DOJ browser is still starting.")?;
    let url = window.url().map_err(|error| error.to_string())?;
    if !is_doj(&url)
        || !matches!(url.path().split('/').nth(1), Some("epstein"))
        || url.path().starts_with("/epstein/files/")
    {
        return Err(
            "Return to the DOJ library in the browser and complete any verification prompts."
                .into(),
        );
    }
    Ok(window)
}

pub async fn evaluate<T: DeserializeOwned>(window: &Webview, script: &str) -> Result<T, String> {
    let (send, receive) = oneshot::channel();
    let sender = Mutex::new(Some(send));
    window
        .eval_with_callback(script, move |value| {
            if let Ok(mut sender) = sender.lock() {
                if let Some(send) = sender.take() {
                    let _ = send.send(value);
                }
            }
        })
        .map_err(|error| error.to_string())?;
    let value = tokio::time::timeout(Duration::from_secs(3), receive)
        .await
        .map_err(|_| "The DOJ browser did not respond.".to_string())?
        .map_err(|_| "The DOJ browser closed or navigated.".to_string())?;
    serde_json::from_str(&value)
        .map_err(|_| "The DOJ browser returned an unexpected response.".into())
}

pub async fn page_links(app: &AppHandle) -> Result<Vec<String>, String> {
    let window = session(app)?;
    let links: Vec<String> = evaluate(
        &window,
        r#"
        (() => {
          if (location.origin !== "https://www.justice.gov") return [];
          return Array.from(document.querySelectorAll('a[href*="/epstein/files/"]'),
            link => link.href).slice(0, 2000);
        })()
    "#,
    )
    .await?;
    Ok(links)
}
