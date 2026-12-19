//! MadCAD: Save As and exports without the system's save dialog. A design goes to the projects
//! folder and anything else (STL, 3MF, STEP, DXF, PDF...) to the exports folder, both set in
//! Preferences ▸ General; only the file's name is asked for, in a small card in the app.
//! "Other place…" in the card still opens the system dialog.

use std::cell::RefCell;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll};

use crate::SolveApp;
use crate::file_picker::FilePickerFuture;

/// The card's answer, filled when the person saves or cancels; the picker future reads it.
type Answer = Rc<RefCell<Option<Option<String>>>>;

pub(crate) struct Prompt {
    name: String,
    extension: String,
    folder: PathBuf,
    extensions: Vec<String>,
    answer: Answer,
    error: Option<String>,
}

struct Waiting(Answer);

impl Future for Waiting {
    type Output = Option<String>;
    fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Option<String>> {
        match self.0.borrow_mut().take() {
            Some(answer) => Poll::Ready(answer),
            None => Poll::Pending,
        }
    }
}

/// The folder a design (`project`) or an export is saved in: the one set in Preferences, or
/// Documents/MadCAD/Projekty (Eksporty) when none is set.
pub(crate) fn folder(app: &SolveApp, project: bool) -> PathBuf {
    let set = if project { &app.preferences.projects_folder } else { &app.preferences.exports_folder };
    let set = set.trim();
    if !set.is_empty() {
        return PathBuf::from(set);
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default();
    home.join("Documents").join("MadCAD").join(if project { "Projekty" } else { "Eksporty" })
}

fn is_project(extensions: &[&str]) -> bool {
    extensions.first().is_some_and(|e| e.eq_ignore_ascii_case(solidcraft_engine::io::DESIGN_EXT))
}

/// The card in place of the system's save dialog, when MadCAD saves without it. `None`: the
/// system dialog is used (turned off, the browser build, or nothing to save to).
pub(crate) fn begin(app: &mut SolveApp, name: &str, extensions: &[&str]) -> Option<FilePickerFuture> {
    if !app.preferences.quick_save || cfg!(target_arch = "wasm32") || app.services.pick_save.is_none() {
        return None;
    }
    let path = Path::new(name);
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_string)
        .or_else(|| extensions.first().map(|e| e.to_string()))
        .unwrap_or_default();
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or(name).to_string();
    let answer: Answer = Rc::new(RefCell::new(None));
    app.quick_save = Some(Prompt {
        name: stem,
        extension,
        folder: folder(app, is_project(extensions)),
        extensions: extensions.iter().map(|e| e.to_string()).collect(),
        answer: answer.clone(),
        error: None,
    });
    Some(Box::pin(Waiting(answer)))
}

/// A name typed in the card as a file name: no folders, no characters a file system refuses.
pub(crate) fn clean_name(name: &str) -> String {
    let cleaned: String = name.chars().map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() { '-' } else { c }).collect();
    cleaned.trim().trim_matches('.').trim().to_string()
}

/// The path the card saves to, the folder created when missing.
fn target(prompt: &Prompt) -> Result<PathBuf, String> {
    let name = clean_name(&prompt.name);
    if name.is_empty() {
        return Err(crate::i18n::tr("quick_save.no_name").to_string());
    }
    std::fs::create_dir_all(&prompt.folder).map_err(|e| format!("{}: {e}", prompt.folder.display()))?;
    let lower = name.to_lowercase();
    let with_ext = if prompt.extension.is_empty() || lower.ends_with(&format!(".{}", prompt.extension.to_lowercase())) {
        name
    } else {
        format!("{name}.{}", prompt.extension)
    };
    Ok(prompt.folder.join(with_ext))
}

/// Draw the card while it is asked for; answer the picker when the person decides.
pub(crate) fn show(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(mut prompt) = app.quick_save.take() else { return };
    let tr = |id: &str| crate::i18n::tr(id).to_string();
    let mut decided: Option<Option<String>> = None;
    let mut elsewhere = false;
    let exists = target_exists(&prompt);
    let modal = crate::ui_kit::Container::new(ctx, crate::ui_kit::Surface::Window).modal(egui::Id::new("sc_quick_save")).show(ctx, |ui| {
        ui.set_width(420.0);
        crate::ui_kit::text(ui, &tr(if is_project_prompt(&prompt) { "quick_save.title_project" } else { "quick_save.title_export" }), crate::ui_kit::Text::Heading("quick_save"));
        ui.add_space(6.0);
        let enter = ui
            .horizontal(|ui| {
                ui.set_width(400.0);
                let enter = crate::ui_kit::focused_text_field(ui, &mut prompt.name, &tr("quick_save.name_hint"));
                if !prompt.extension.is_empty() {
                    ui.label(format!(".{}", prompt.extension));
                }
                enter
            })
            .inner;
        crate::ui_kit::text(ui, &crate::i18n::format("quick_save.folder", &[("folder", &prompt.folder.display().to_string())]), crate::ui_kit::Text::Hint("quick_save_folder"));
        if exists {
            crate::ui_kit::text(ui, &tr("quick_save.exists"), crate::ui_kit::Text::Note("quick_save_exists"));
        }
        if let Some(error) = &prompt.error {
            crate::ui_kit::text(ui, error, crate::ui_kit::Text::Report("error", true));
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let save = crate::ui_kit::button(ui, &tr(if exists { "quick_save.replace" } else { "quick_save.save" }), crate::ui_kit::Button::Primary);
            crate::scenario::publish_handle("quick_save:save", save.rect.center());
            let cancel = crate::ui_kit::button(ui, &tr("quick_save.cancel"), crate::ui_kit::Button::Normal);
            let other = crate::ui_kit::button(ui, &tr("quick_save.elsewhere"), crate::ui_kit::Button::Normal);
            if save.clicked() || enter {
                match target(&prompt) {
                    Ok(path) => decided = Some(Some(path.to_string_lossy().into_owned())),
                    Err(e) => prompt.error = Some(e),
                }
            }
            if cancel.clicked() {
                decided = Some(None);
            }
            if other.clicked() {
                elsewhere = true;
            }
        });
    });
    if decided.is_none() && !elsewhere && (modal.should_close() || ctx.input(|i| i.key_pressed(egui::Key::Escape))) {
        decided = Some(None);
    }
    if elsewhere {
        // The system dialog answers the same picker.
        let name = format!("{}.{}", clean_name(&prompt.name), prompt.extension);
        let extensions: Vec<&str> = prompt.extensions.iter().map(String::as_str).collect();
        if let Some(pick) = app.services.pick_save.as_ref() {
            let future = pick(&name, &extensions);
            let answer = prompt.answer.clone();
            app.quick_save_elsewhere = Some((future, answer));
        } else {
            *prompt.answer.borrow_mut() = Some(None);
        }
        ctx.request_repaint();
        return;
    }
    match decided {
        Some(answer) => {
            *prompt.answer.borrow_mut() = Some(answer);
            ctx.request_repaint();
        }
        None => app.quick_save = Some(prompt),
    }
}

/// The system dialog asked for from the card: its answer becomes the card's.
pub(crate) fn tick_elsewhere(app: &mut SolveApp, ctx: &egui::Context) {
    let Some((future, answer)) = app.quick_save_elsewhere.as_mut() else { return };
    let waker = std::task::Waker::noop();
    if let Poll::Ready(path) = future.as_mut().poll(&mut Context::from_waker(waker)) {
        *answer.borrow_mut() = Some(path);
        app.quick_save_elsewhere = None;
        ctx.request_repaint();
    } else {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
}

fn is_project_prompt(prompt: &Prompt) -> bool {
    prompt.extension.eq_ignore_ascii_case(solidcraft_engine::io::DESIGN_EXT)
}

fn target_exists(prompt: &Prompt) -> bool {
    let name = clean_name(&prompt.name);
    !name.is_empty() && !prompt.extension.is_empty() && prompt.folder.join(format!("{name}.{}", prompt.extension)).exists()
}

/// Preferences ▸ General ▸ Saving: the switch and the two folders.
pub fn prefs_rows(app: &mut SolveApp, ui: &mut egui::Ui) {
    crate::ui_kit::checkbox(ui, crate::i18n::tr("quick_save.enabled"), &mut app.preferences.quick_save);
    crate::ui_kit::text(ui, crate::i18n::tr("quick_save.note"), crate::ui_kit::Text::Hint("quick_save"));
    for (project, label) in [(true, "quick_save.projects_folder"), (false, "quick_save.exports_folder")] {
        ui.add_space(4.0);
        ui.label(crate::i18n::tr(label));
        ui.horizontal(|ui| {
            let shown = folder(app, project).display().to_string();
            let mut text = if project { app.preferences.projects_folder.clone() } else { app.preferences.exports_folder.clone() };
            let (_, changed) = crate::ui_kit::text_field(ui, &mut text, &shown);
            if changed {
                if project {
                    app.preferences.projects_folder = text;
                } else {
                    app.preferences.exports_folder = text;
                }
            }
            if crate::ui_kit::button(ui, crate::i18n::tr("quick_save.choose"), crate::ui_kit::Button::Small).clicked() {
                pick_folder(app, project);
            }
        });
    }
}

/// Choose the folder with the system's dialog; the answer goes into the setting.
fn pick_folder(app: &mut SolveApp, project: bool) {
    if app.file_picker_busy() {
        return;
    }
    let start = folder(app, project);
    let _ = std::fs::create_dir_all(&start);
    let future = app.services.pick_folder.as_ref().map(|pick| pick(&start.to_string_lossy()));
    app.begin_picker(
        future,
        Box::new(move |app, chosen| {
            if let Some(chosen) = chosen {
                if project {
                    app.preferences.projects_folder = chosen;
                } else {
                    app.preferences.exports_folder = chosen;
                }
            }
        }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_become_file_names() {
        assert_eq!(clean_name("  Wspornik/1: v2  "), "Wspornik-1- v2");
        assert_eq!(clean_name("..."), "");
    }

    #[test]
    fn designs_and_exports_go_to_their_own_folders() {
        let dir = std::env::temp_dir().join(format!("madcad-quick-save-{}", std::process::id()));
        let mut app = SolveApp::new(Default::default(), Default::default());
        app.preferences.projects_folder = dir.join("p").to_string_lossy().into_owned();
        app.preferences.exports_folder = dir.join("e").to_string_lossy().into_owned();
        assert_eq!(folder(&app, true), dir.join("p"));
        assert_eq!(folder(&app, false), dir.join("e"));
        app.preferences.projects_folder.clear();
        assert!(folder(&app, true).ends_with("Documents/MadCAD/Projekty"));
        let p = Prompt {
            name: "Uchwyt".into(),
            extension: "stl".into(),
            folder: dir.join("e"),
            extensions: vec!["stl".into()],
            answer: Rc::new(RefCell::new(None)),
            error: None,
        };
        assert_eq!(target(&p).unwrap(), dir.join("e").join("Uchwyt.stl"));
        assert!(dir.join("e").is_dir(), "the folder is made when missing");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn madcad_saves_without_the_system_dialog_by_default() {
        let p = crate::prefs::Prefs::default();
        assert!(p.quick_save);
        assert!(p.projects_folder.is_empty() && p.exports_folder.is_empty());
    }
}
