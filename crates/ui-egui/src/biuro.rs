//! Send the open design to a job in MAD-MAG Biuro (the office program's local server, port 8790).
//! On the same computer it works without pairing; another computer pairs once with the code shown
//! in Biuro (Settings, Connect phone). The design goes as a `.sc` file into the job's files.

use crate::SolveApp;
use crate::theme::Tokens;
use crate::ui_kit::{self, FileView};
use serde_json::{Value, json};

pub const DEFAULT_URL: &str = "http://127.0.0.1:8790";

#[derive(Clone)]
struct Job {
    id: i64,
    number: String,
    title: String,
    client: String,
}

struct Fail {
    message: String,
    pairing: bool,
}

enum Reply {
    Jobs(Result<Vec<Job>, Fail>),
    Sent(Result<String, Fail>),
    Paired(Result<(String, String), Fail>),
}

#[derive(Default)]
pub struct State {
    query: String,
    jobs: Vec<Job>,
    asked: bool,
    busy: bool,
    message: Option<(String, bool)>,
    needs_pairing: bool,
    connection: bool,
    address: String,
    code: String,
    #[cfg(not(target_arch = "wasm32"))]
    rx: Option<std::sync::mpsc::Receiver<Reply>>,
}

impl State {
    /// Asks Biuro for its jobs again when the page is next shown.
    pub(crate) fn refresh(&mut self) {
        self.asked = false;
        self.connection = false;
        self.message = None;
    }
}

fn base(app: &SolveApp) -> String {
    let url = app.preferences.biuro_url.trim();
    if url.is_empty() { DEFAULT_URL.into() } else { url.into() }
}

/// "192.168.1.20" or "http://host:port" as `http://host:port` (port 8790 when none is given).
pub fn normalize(address: &str) -> String {
    let a = address.trim().trim_end_matches('/');
    if a.is_empty() {
        return DEFAULT_URL.into();
    }
    let rest = a.strip_prefix("http://").or_else(|| a.strip_prefix("https://")).unwrap_or(a);
    let scheme = if a.starts_with("https://") { "https" } else { "http" };
    let host = rest.split('/').next().unwrap_or(rest);
    let has_port = host.rsplit_once(':').is_some_and(|(_, p)| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
    if has_port { format!("{scheme}://{host}") } else { format!("{scheme}://{host}:8790") }
}

fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn tr(id: &str) -> String {
    crate::i18n::tr(id).to_string()
}

#[cfg(not(target_arch = "wasm32"))]
type Http = crate::agent_chat::backend::HttpFn;

#[cfg(not(target_arch = "wasm32"))]
fn call(http: &Http, base: &str, token: &str, path: &str, content_type: &str, body: Vec<u8>) -> Result<Value, Fail> {
    let mut headers = vec![("X-Biuro".to_string(), "1".to_string()), ("Content-Type".to_string(), content_type.to_string())];
    if !token.is_empty() {
        headers.push(("Cookie".into(), format!("biuro_token={token}")));
    }
    let request = crate::agent_chat::backend::HttpRequest { method: "POST", url: format!("{base}{path}"), headers, body: Some(body), timeout_s: 30 };
    let offline = || Fail { message: crate::i18n::format("biuro.offline", &[("address", base)]), pairing: false };
    let (status, bytes) = http(&request).map_err(|_| offline())?;
    if status == 401 {
        return Err(Fail { message: tr("biuro.not_paired"), pairing: true });
    }
    let answer: Value = serde_json::from_slice(&bytes).map_err(|_| offline())?;
    if answer["ok"] != json!(true) {
        let message = answer["error"].as_str().map(str::to_string).unwrap_or_else(|| tr("biuro.failed"));
        return Err(Fail { message, pairing: false });
    }
    Ok(answer["data"].clone())
}

#[cfg(not(target_arch = "wasm32"))]
fn spawn(app: &mut SolveApp, ctx: &egui::Context, work: impl FnOnce(&Http) -> Reply + Send + 'static) {
    let Some(http) = app.services.agent_http.clone() else {
        app.home.biuro.message = Some((tr("ui.ai_no_http"), true));
        return;
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let ctx = ctx.clone();
    app.home.biuro.rx = Some(rx);
    app.home.biuro.busy = true;
    let _ = std::thread::Builder::new().name("madcad-biuro".into()).spawn(move || {
        let _ = tx.send(work(&http));
        ctx.request_repaint();
    });
}

fn load(app: &mut SolveApp, ctx: &egui::Context) {
    app.home.biuro.asked = true;
    #[cfg(not(target_arch = "wasm32"))]
    {
        let (base, token, query) = (base(app), app.preferences.biuro_token.clone(), app.home.biuro.query.trim().to_string());
        spawn(app, ctx, move |http| {
            let body = json!({"show": "otwarte", "q": query}).to_string().into_bytes();
            Reply::Jobs(call(http, &base, &token, "/api/jobs", "application/json", body).map(|data| {
                data.as_array()
                    .map(|rows| {
                        rows.iter()
                            .filter_map(|j| {
                                Some(Job {
                                    id: j["id"].as_i64()?,
                                    number: j["number"].as_str().unwrap_or_default().into(),
                                    title: j["title"].as_str().unwrap_or_default().into(),
                                    client: j["client_name"].as_str().unwrap_or_default().into(),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            }))
        });
    }
    #[cfg(target_arch = "wasm32")]
    let _ = ctx;
}

fn send(app: &mut SolveApp, ctx: &egui::Context, job: Job) {
    let bytes = match app.session.design_container(solidcraft_engine::io::DesignCompression::Fast, true, false) {
        Ok(bytes) => bytes,
        Err(e) => {
            app.home.biuro.message = Some((e.to_string(), true));
            return;
        }
    };
    let name = format!("{}.{}", app.session.save_as_name(), solidcraft_engine::io::DESIGN_EXT);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let (base, token) = (base(app), app.preferences.biuro_token.clone());
        spawn(app, ctx, move |http| {
            let path = format!("/api/file?job={}&name={}", job.id, encode(&name));
            Reply::Sent(call(http, &base, &token, &path, "application/octet-stream", bytes).map(|_| {
                let label = if job.number.is_empty() { job.title.clone() } else { format!("{} {}", job.number, job.title) };
                crate::i18n::format("biuro.sent", &[("file", &name), ("job", label.trim())])
            }))
        });
    }
    #[cfg(target_arch = "wasm32")]
    let _ = (ctx, job, bytes, name);
}

fn pair(app: &mut SolveApp, ctx: &egui::Context) {
    let base = normalize(&app.home.biuro.address);
    let code = app.home.biuro.code.trim().to_string();
    if code.is_empty() {
        // The same computer: an address only, no key.
        app.preferences.biuro_url = if base == DEFAULT_URL { String::new() } else { base };
        app.preferences.biuro_token.clear();
        app.home.biuro.connection = false;
        load(app, ctx);
        return;
    }
    #[cfg(not(target_arch = "wasm32"))]
    spawn(app, ctx, move |http| {
        let body = json!({"code": code, "name": "MadCAD"}).to_string().into_bytes();
        Reply::Paired(call(http, &base, "", "/api/pair", "application/json", body).and_then(|data| match data["token"].as_str() {
            Some(token) if !token.is_empty() => Ok((base.clone(), token.to_string())),
            _ => Err(Fail { message: tr("biuro.update_biuro"), pairing: true }),
        }))
    });
}

fn poll(app: &mut SolveApp, ctx: &egui::Context) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let Some(reply) = app.home.biuro.rx.as_ref().and_then(|rx| rx.try_recv().ok()) else { return };
        let s = &mut app.home.biuro;
        s.rx = None;
        s.busy = false;
        match reply {
            Reply::Jobs(Ok(jobs)) => {
                s.jobs = jobs;
                s.needs_pairing = false;
                s.message = None;
            }
            Reply::Sent(Ok(text)) => {
                s.message = None;
                app.set_status(text, false);
                app.home.open = false;
            }
            Reply::Paired(Ok((url, token))) => {
                s.connection = false;
                s.code.clear();
                app.preferences.biuro_url = url;
                app.preferences.biuro_token = token;
                load(app, ctx);
            }
            Reply::Jobs(Err(fail)) | Reply::Sent(Err(fail)) | Reply::Paired(Err(fail)) => {
                if fail.pairing {
                    s.needs_pairing = true;
                }
                s.message = Some((fail.message, true));
            }
        }
    }
    #[cfg(target_arch = "wasm32")]
    let _ = (app, ctx);
}

/// The File view's "Send to job" page.
pub(crate) fn content(app: &mut SolveApp, ui: &mut egui::Ui) {
    let t = Tokens::get();
    let ctx = ui.ctx().clone();
    poll(app, &ctx);
    if !app.home.biuro.asked {
        load(app, &ctx);
    }
    if app.home.biuro.connection {
        connection(app, ui, &ctx);
        return;
    }
    let busy = app.home.biuro.busy;
    ui.horizontal(|ui| {
        ui.set_max_width(t.file_nav_width * 2.0);
        let (enter, changed) = ui_kit::text_field(ui, &mut app.home.biuro.query, crate::i18n::tr("biuro.search"));
        if (enter || changed) && !busy {
            load(app, &ctx);
        }
    });
    ui.add_space(t.space_12);
    if let Some((message, error)) = &app.home.biuro.message {
        ui_kit::text(ui, message, if *error { ui_kit::Text::Error("biuro_status") } else { ui_kit::Text::Inline });
        ui.add_space(t.space_12);
    }
    if busy {
        ui.spinner();
        ui.add_space(t.space_12);
    }
    let jobs = app.home.biuro.jobs.clone();
    if jobs.is_empty() && !busy && app.home.biuro.message.is_none() {
        ui_kit::text(ui, crate::i18n::tr("biuro.empty"), ui_kit::Text::Inline);
    }
    let mut picked = None;
    ui.add_enabled_ui(!busy, |ui| {
        FileView::grid(ui, "home_biuro", FileView::tile_min_width(), jobs.len(), |ui, index, width| {
            let Some(job) = jobs.get(index) else { return };
            let subtitle = [job.number.as_str(), job.client.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ");
            let title = if job.title.is_empty() { job.number.as_str() } else { job.title.as_str() };
            let response = FileView::action_tile(ui, &format!("home:biuro:{}", job.id), width, "export", title, &subtitle, false);
            if response.clicked() {
                picked = Some(job.clone());
            }
        });
    });
    if let Some(job) = picked {
        send(app, &ctx, job);
    }
    ui.add_space(t.file_section_gap);
    let label = if app.home.biuro.needs_pairing { "biuro.connect" } else { "biuro.connection" };
    if ui_kit::text_button(ui, crate::i18n::tr(label), !busy).clicked() {
        let address = base(app).trim_start_matches("http://").to_string();
        let s = &mut app.home.biuro;
        s.connection = true;
        s.address = address;
        s.code.clear();
        s.message = None;
    }
}

fn connection(app: &mut SolveApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    let t = Tokens::get();
    FileView::detail(ui, crate::i18n::tr("biuro.connection_hint"));
    ui.add_space(t.space_12);
    ui.set_max_width(t.file_nav_width * 2.0);
    ui_kit::text(ui, crate::i18n::tr("biuro.address"), ui_kit::Text::Inline);
    ui_kit::text_field(ui, &mut app.home.biuro.address, "127.0.0.1:8790");
    ui.add_space(t.space_6);
    ui_kit::text(ui, crate::i18n::tr("biuro.code"), ui_kit::Text::Inline);
    let (enter, _) = ui_kit::text_field(ui, &mut app.home.biuro.code, "");
    if let Some((message, true)) = &app.home.biuro.message {
        ui.add_space(t.space_6);
        ui_kit::text(ui, message, ui_kit::Text::Error("biuro_status"));
    }
    ui.add_space(t.space_12);
    let busy = app.home.biuro.busy;
    let mut save = enter && !busy;
    ui.horizontal(|ui| {
        ui.add_enabled_ui(!busy, |ui| {
            if ui_kit::primary_button(ui, crate::i18n::tr("biuro.save")).clicked() {
                save = true;
            }
        });
        if ui_kit::text_button(ui, crate::i18n::tr("biuro.back"), !busy).clicked() {
            app.home.biuro.connection = false;
            app.home.biuro.message = None;
        }
    });
    if save {
        app.home.biuro.message = None;
        pair(app, ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_get_a_scheme_and_the_biuro_port() {
        assert_eq!(normalize(""), DEFAULT_URL);
        assert_eq!(normalize("192.168.1.20"), "http://192.168.1.20:8790");
        assert_eq!(normalize("http://192.168.1.20:9000/"), "http://192.168.1.20:9000");
        assert_eq!(normalize("127.0.0.1:8790"), DEFAULT_URL);
    }

    fn wait(h: &mut crate::scenario::Harness) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while h.app.home.biuro.busy && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(2));
            poll(&mut h.app, &h.ctx);
        }
        assert!(!h.app.home.biuro.busy);
    }

    #[test]
    fn jobs_are_listed_and_the_design_goes_to_the_picked_one() {
        use std::sync::{Arc, Mutex};
        let mut h = crate::scenario::Harness::new();
        h.app.run("solid.box", json!({"length": 2, "width": 3, "height": 4})).unwrap();
        let log: Arc<Mutex<Vec<(String, Vec<(String, String)>, usize)>>> = Arc::default();
        let seen = log.clone();
        h.app.services.agent_http = Some(Arc::new(move |r| {
            seen.lock().unwrap().push((r.url.clone(), r.headers.clone(), r.body.as_ref().map_or(0, Vec::len)));
            if r.url.ends_with("/api/jobs") {
                Ok((200, br#"{"ok":true,"data":[{"id":7,"number":"Z/3/2026","title":"Brama","client_name":"Nowak"}]}"#.to_vec()))
            } else {
                Ok((200, br#"{"ok":true,"data":{"id":1}}"#.to_vec()))
            }
        }));
        let ctx = h.ctx.clone();
        load(&mut h.app, &ctx);
        wait(&mut h);
        assert_eq!(h.app.home.biuro.jobs.len(), 1);
        let job = h.app.home.biuro.jobs[0].clone();
        send(&mut h.app, &ctx, job);
        wait(&mut h);
        let log = log.lock().unwrap();
        let (url, headers, size) = &log[1];
        assert!(url.starts_with("http://127.0.0.1:8790/api/file?job=7&name="), "{url}");
        assert!(url.ends_with(".sc"), "{url}");
        assert!(headers.iter().any(|(k, v)| k == "X-Biuro" && v == "1"));
        assert!(*size > 0);
        let (text, _, error) = h.app.status.clone().unwrap();
        assert!(!error && text.contains("Z/3/2026"), "{text}");
    }

    #[test]
    fn unpaired_computers_are_told_to_connect() {
        let mut h = crate::scenario::Harness::new();
        h.app.services.agent_http = Some(std::sync::Arc::new(|_| Ok((401, br#"{"ok":false}"#.to_vec()))));
        let ctx = h.ctx.clone();
        load(&mut h.app, &ctx);
        wait(&mut h);
        assert!(h.app.home.biuro.needs_pairing);
    }

    #[test]
    fn file_names_are_encoded_for_the_query() {
        assert_eq!(encode("Brama ząb.sc"), "Brama%20z%C4%85b.sc");
    }
}
