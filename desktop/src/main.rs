#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod credentials;
mod history;
mod hub;
mod mic;
mod models;
mod ollama;
mod platform;
mod settings;
mod usage;
mod vad;
use anyhow::{anyhow, ensure, Result};
use serde_json::{json, Value};
use settings::Settings;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder,
};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Shortcut, ShortcutState};
use voice::{
    session::{Session, Stage},
    worker::Engine,
    writing::{self, Connection, Draft, Protocol},
};
type Response<T> = Result<T, String>;
type App = Arc<Controller>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
struct Controller {
    handle: AppHandle,
    root: PathBuf,
    config: Mutex<Settings>,
    vault: credentials::Vault,
    history: history::Store,
    model_changes: Mutex<()>,
    pool: models::Pool,
    current: Mutex<Current>,
    recent: Mutex<Vec<String>>,
    last: Mutex<Value>,
    warm_error: Mutex<String>,
    registered: AtomicBool,
    capturing: AtomicBool,
    downloading: AtomicBool,
    paused: AtomicBool,
}
struct LiveOutcome {
    raw: String,
    recognition_ms: u128,
    samples: usize,
}
struct LiveCapture {
    stop: std::sync::mpsc::SyncSender<()>,
    task: tauri::async_runtime::JoinHandle<Result<LiveOutcome>>,
}
#[derive(Default)]
struct Current {
    session: Session,
    live: Option<LiveCapture>,
    target: Option<platform::Target>,
    task: Option<tauri::async_runtime::JoinHandle<()>>,
    plan: Option<Plan>,
    failed: Option<Retry>,
}
#[derive(Clone)]
struct Retry {
    id: u64,
    raw: String,
    label: String,
    recognition_ms: u128,
    samples: usize,
    imported: bool,
}
enum Input {
    Live(LiveCapture),
    File(Vec<i16>),
    Retry(Retry),
}
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct LearnResult {
    changed: bool,
    added: Vec<String>,
    pairs: Vec<voice::learn::Pair>,
    corrected: String,
}
struct Completed {
    draft: Draft,
    recognition_ms: u128,
    writing_ms: Option<u128>,
    key_ms: Option<u128>,
}
struct Plan {
    cfg: Settings,
    engine: Option<Engine>,
    label: String,
}
fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}
fn position_hud(app: &AppHandle, hud: &tauri::WebviewWindow) {
    let monitor = app
        .cursor_position()
        .ok()
        .and_then(|pos| {
            app.available_monitors().ok()?.into_iter().find(|m| {
                let p = m.position();
                let s = m.size();
                pos.x >= p.x as f64
                    && pos.x < (p.x + s.width as i32) as f64
                    && pos.y >= p.y as f64
                    && pos.y < (p.y + s.height as i32) as f64
            })
        })
        .or_else(|| hud.current_monitor().ok().flatten())
        .or_else(|| app.primary_monitor().ok().flatten());
    if let Some(m) = monitor {
        let z = m.scale_factor();
        let x = m.position().x as f64 / z + (m.size().width as f64 / z - 218.) / 2.;
        let y = m.position().y as f64 / z + m.size().height as f64 / z - 126.;
        let _ = hud.set_position(tauri::LogicalPosition::new(x, y));
    }
}
fn wayland() -> bool {
    cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some()
}
impl Controller {
    fn cfg(&self) -> Settings {
        self.config.lock().unwrap().clone()
    }
    fn notify(&self, phase: &str, message: &str) {
        let event = json!({"phase":phase,"message":message});
        *self.last.lock().unwrap() = event.clone();
        let _ = self.handle.emit("status", event);
        let handle = self.handle.clone();
        let hide = phase == "idle" || phase == "error";
        let _ = self.handle.run_on_main_thread(move || {
            if let Some(h) = handle.get_webview_window("hud") {
                if hide {
                    platform::hide_hud(&h);
                } else {
                    position_hud(&handle, &h);
                    platform::show_hud(&h);
                }
            }
        });
    }
    fn prepare(self: &App) {
        let cfg = self.cfg();
        self.warm_error.lock().unwrap().clear();
        if cfg.engine == "remote" {
            return;
        }
        let Ok(e) = models::engine(&self.root, &cfg, cfg.engine == "apple") else {
            return;
        };
        if cfg!(target_os = "macos")
            && cfg.fallback_apple
            && matches!(cfg.engine.as_str(), "qwen" | "qwenLarge")
        {
            if let Ok(fast) = models::engine(&self.root, &cfg, true) {
                let a = self.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = a.pool.prepare(fast).await;
                });
            }
        }
        let app = self.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(failure) = app.pool.prepare(e.clone()).await {
                let now = app.cfg();
                if models::engine(&app.root, &now, now.engine == "apple").ok() == Some(e) {
                    *app.warm_error.lock().unwrap() = err(failure);
                }
            }
            let _ = app.handle.emit("refresh", ());
        });
    }
    fn status(&self) -> Value {
        let c = self.cfg();
        let ready =
            models::engine(&self.root, &c, c.engine == "apple").is_ok_and(|e| self.pool.ready(&e));
        json!({"config":c,"defaultPrompts":[writing::DEFAULT_PROMPT,writing::ENGLISH_PROMPT],"state":self.last.lock().unwrap().clone(),"os":std::env::consts::OS,
        "warmError":self.warm_error.lock().unwrap().clone(),
        "customAvailable": !c.custom_path.is_empty() && std::path::Path::new(&c.custom_path).is_dir(),
        "hotkey":self.registered.load(Ordering::Relaxed),"ready":ready,
        "appleSilicon":models::APPLE_SILICON,
        "qwen":models::installed(&self.root,"qwen"),"qwenLarge":models::installed(&self.root,"qwenLarge"),
        "permissions":platform::permissions(false),"wayland":wayland()})
    }
    fn plan(&self) -> Result<Plan> {
        let cfg = self.cfg();
        let mut label = cfg.engine.clone();
        let engine = if cfg.engine == "remote" {
            None
        } else {
            let mut e = models::engine(&self.root, &cfg, cfg.engine == "apple")?;
            if cfg!(target_os = "macos")
                && cfg.fallback_apple
                && matches!(cfg.engine.as_str(), "qwen" | "qwenLarge")
                && !self.pool.ready(&e)
            {
                let fast = models::engine(&self.root, &cfg, true)?;
                if self.pool.ready(&fast) {
                    label = "apple".into();
                    e = fast;
                }
            }
            Some(e)
        };
        Ok(Plan { cfg, engine, label })
    }
    fn escape(&self, on: bool) {
        if wayland() {
            return;
        }
        let g = self.handle.global_shortcut();
        if on {
            let _ = g.register("Escape");
        } else {
            let _ = g.unregister("Escape");
        }
    }
    fn cancel(&self, expected: Option<u64>, reason: &str) {
        let mut c = self.current.lock().unwrap();
        let id = expected.unwrap_or(c.session.id());
        if !c.session.cancel(id) {
            return;
        }
        if let Some(live) = c.live.take() {
            let _ = live.stop.try_send(());
            live.task.abort();
        }
        if let Some(t) = c.task.take() {
            t.abort();
        }
        c.target = None;
        c.plan = None;
        drop(c);
        self.escape(false);
        self.notify(if reason.is_empty() { "idle" } else { "error" }, reason);
        if !reason.is_empty() {
            show(&self.handle);
        }
    }
    fn start(self: &App, preview: bool, file: Option<Vec<i16>>) -> Result<()> {
        let plan = self.plan()?;
        let mut c = self.current.lock().unwrap();
        ensure!(c.session.stage() == Stage::Idle, "Dictation busy");
        let target = if preview {
            None
        } else {
            platform::Target::capture().map_err(|e| anyhow!(e))?
        };
        if plan.cfg.auto_insert {
            c.target = target;
        }
        let id = c.session.start().unwrap();
        self.notify("recording", &plan.label);
        if file.is_none() {
            let a = self.handle.clone();
            let app = self.clone();
            let limit = self.clone();
            let mic = mic::start(
                plan.cfg.device.clone(),
                move |n| {
                    let _ = a.emit("level", n);
                },
                move |e| {
                    let a = app.clone();
                    let _ = app
                        .handle
                        .run_on_main_thread(move || a.cancel(Some(id), &e));
                },
                move || {
                    let a = limit.clone();
                    let _ = limit.handle.run_on_main_thread(move || {
                        let id_matches = a.current.lock().unwrap().session.id() == id;
                        if id_matches {
                            a.stop(None)
                        }
                    });
                },
            );
            // Stream VAD-committed speech segments directly into ASR while the user is still speaking.
            let runner = self.clone();
            let live_engine = plan.engine.clone();
            let live_cfg = plan.cfg.clone();
            let asr_context = if live_engine.is_some() || live_cfg.share_terms {
                voice::worker::format_asr_context(&live_cfg.dictionary)
            } else {
                String::new()
            };
            let mut segments = mic.segments;
            let done = mic.done;
            let task = tauri::async_runtime::spawn(async move {
                let mut parts = Vec::new();
                let mut recognition_ms = 0u128;
                let remote = if live_engine.is_none() {
                    let conn = live_cfg.find(&live_cfg.speech_id)?.clone();
                    let key = runner.vault.read(&conn, false).await?;
                    Some((conn, key))
                } else {
                    None
                };
                while let Some(seg) = segments.recv().await {
                    let t = Instant::now();
                    let piece = if let Some(e) = &live_engine {
                        runner
                            .pool
                            .recognize_segment(e.clone(), &seg, &asr_context)
                            .await?
                    } else if let Some((conn, key)) = &remote {
                        conn.speech(key.as_str(), &seg, &asr_context).await?
                    } else {
                        String::new()
                    };
                    recognition_ms += t.elapsed().as_millis();
                    if !piece.is_empty() {
                        parts.push(piece);
                    }
                }
                let summary = done.await??;
                if parts.is_empty() {
                    if let Some(fallback) = summary.fallback_pcm {
                        let t = Instant::now();
                        let piece = if let Some(e) = &live_engine {
                            runner
                                .pool
                                .recognize(e.clone(), &fallback, &asr_context)
                                .await?
                        } else if let Some((conn, key)) = &remote {
                            conn.speech(key.as_str(), &fallback, &asr_context).await?
                        } else {
                            String::new()
                        };
                        recognition_ms += t.elapsed().as_millis();
                        if !piece.is_empty() {
                            parts.push(piece);
                        }
                    }
                }
                Ok(LiveOutcome {
                    raw: models::join_segments(&parts),
                    recognition_ms,
                    samples: summary.total_samples,
                })
            });
            c.live = Some(LiveCapture {
                stop: mic.stop,
                task,
            });
        }
        c.plan = Some(plan);
        drop(c);
        if self.cfg().engine != "remote" {
            self.prepare();
        }
        self.escape(true);
        if file.is_some() {
            self.stop(file);
        }
        Ok(())
    }
    fn toggle(self: &App, preview: bool) {
        let stage = self.current.lock().unwrap().session.stage();
        if stage == Stage::Recording {
            self.stop(None)
        } else if stage == Stage::Idle {
            if let Err(e) = self.start(preview, None) {
                self.notify("error", &err(e));
                show(&self.handle)
            }
        }
    }
    fn stop(self: &App, file: Option<Vec<i16>>) {
        let mut c = self.current.lock().unwrap();
        let id = c.session.id();
        if !c.session.advance(id, Stage::Recognizing) {
            return;
        }
        let plan = c.plan.take().unwrap();
        let input = match file {
            Some(pcm) => Input::File(pcm),
            None => {
                let live = c.live.take().expect("active microphone");
                let _ = live.stop.try_send(());
                Input::Live(live)
            }
        };
        self.notify("recognizing", &plan.label);
        self.launch(&mut c, plan, input);
    }
    fn launch(self: &App, c: &mut Current, plan: Plan, input: Input) {
        let id = c.session.id();
        let app = self.clone();
        c.task = Some(tauri::async_runtime::spawn(async move {
            let run = async {
                let (completed, samples, imported) = app.process(id, &plan, input).await?;
                Ok::<_, anyhow::Error>((completed, samples, imported))
            };
            let result = tokio::time::timeout(Duration::from_secs(360), run)
                .await
                .unwrap_or_else(|_| Err(anyhow!("Session timeout")));
            let h = app.handle.clone();
            let _ = h.run_on_main_thread(move || match result {
                Ok((completed, samples, imported)) => {
                    app.finish(id, completed, &plan, samples, imported)
                }
                Err(e) => app.cancel(Some(id), &err(e)),
            });
        }));
    }
    async fn process(
        &self,
        id: u64,
        plan: &Plan,
        input: Input,
    ) -> Result<(Completed, usize, bool)> {
        let cfg = &plan.cfg;
        let writer = if cfg.write_id.is_empty() {
            None
        } else {
            Some(cfg.find(&cfg.write_id)?)
        };
        // Resolve credentials while ASR finishes. No text leaves until recognition
        // and the session transition have both succeeded.
        let recognize = async {
            let (raw, recognition_ms, samples, imported) = match input {
                Input::Retry(previous) => (
                    previous.raw,
                    previous.recognition_ms,
                    previous.samples,
                    previous.imported,
                ),
                Input::Live(live) => {
                    let outcome = live.task.await??;
                    (outcome.raw, outcome.recognition_ms, outcome.samples, false)
                }
                Input::File(pcm) => {
                    let started = Instant::now();
                    let samples = pcm.len();
                    let asr_context = if plan.engine.is_some() || cfg.share_terms {
                        voice::worker::format_asr_context(&cfg.dictionary)
                    } else {
                        String::new()
                    };
                    let segs = vad::segment_offline(&pcm);
                    let mut parts = Vec::new();
                    if let Some(e) = &plan.engine {
                        for seg in &segs {
                            let s = self
                                .pool
                                .recognize_segment(e.clone(), seg, &asr_context)
                                .await?;
                            if !s.is_empty() {
                                parts.push(s);
                            }
                        }
                    } else {
                        let c = cfg.find(&cfg.speech_id)?;
                        let k = self.vault.read(c, false).await?;
                        for seg in &segs {
                            let s = c.speech(k.as_str(), seg, &asr_context).await?;
                            if !s.is_empty() {
                                parts.push(s);
                            }
                        }
                    }
                    (
                        models::join_segments(&parts),
                        started.elapsed().as_millis(),
                        samples,
                        true,
                    )
                }
            };
            ensure!(!raw.is_empty(), "No speech detected");
            let mut c = self.current.lock().unwrap();
            ensure!(c.session.advance(id, Stage::Rewriting), "Canceled");
            if writer.is_some() {
                self.notify("writing", &plan.label);
                let _ = self.handle.emit_to(
                    "main",
                    "transcript",
                    json!({"text":raw,"recognitionMs":recognition_ms}),
                );
            }
            Ok::<_, anyhow::Error>((raw, recognition_ms, samples, imported, Instant::now()))
        };
        let credentials = async {
            let key = match writer {
                Some(conn) => Some((conn, self.vault.read(conn, false).await)),
                None => None,
            };
            Ok::<_, anyhow::Error>(key)
        };
        let ((raw, recognition_ms, samples, imported, started), provider) =
            tokio::try_join!(recognize, credentials)?;
        let key_ms = writer.map(|_| started.elapsed().as_millis());
        let draft = match provider {
            Some((_, Err(e))) => Draft {
                raw,
                text: String::new(),
                fallback: Some(err(e)),
            },
            Some((conn, Ok(k))) => {
                writing::compose_with_prompt(
                    raw,
                    Some((conn, k.as_str())),
                    if cfg.share_terms { &cfg.dictionary } else { "" },
                    cfg.timeout,
                    &cfg.prompt,
                )
                .await
            }
            None => writing::compose(raw, None, "", 0).await,
        };
        Ok((
            Completed {
                draft,
                recognition_ms,
                key_ms,
                writing_ms: writer.map(|_| started.elapsed().as_millis()),
            },
            samples,
            imported,
        ))
    }
    fn finish(&self, id: u64, completed: Completed, plan: &Plan, samples: usize, imported: bool) {
        let label = &plan.label;
        let Completed {
            draft,
            recognition_ms,
            writing_ms,
            key_ms,
        } = completed;
        let mut c = self.current.lock().unwrap();
        if !c.session.advance(id, Stage::Delivering) {
            return;
        }
        // Keep one retry in memory while preserving raw text in the UI payload so
        // a failed edit never hides the already-recognized transcript.
        c.failed = draft.fallback.as_ref().map(|_| Retry {
            id,
            raw: draft.raw.clone(),
            label: label.clone(),
            recognition_ms,
            samples,
            imported,
        });
        let target = c.target.take();
        // Hide the floating HUD before inserting text so window ordering stays untouched.
        if let Some(h) = self.handle.get_webview_window("hud") {
            platform::hide_hud(&h);
        }
        let (entry, inserted) = if c.failed.is_none() {
            if !draft.text.trim().is_empty() {
                let mut recent = self.recent.lock().unwrap();
                recent.insert(0, draft.text.clone());
                recent.truncate(10);
            }
            (
                usage::Dictation::completed(&draft.text, samples, imported),
                target.is_some_and(|t| t.insert(&draft.text)),
            )
        } else {
            (None, false)
        };
        c.task = None;
        c.session.advance(id, Stage::Idle);
        drop(c);
        self.escape(false);
        self.notify("idle", "");
        let _ = self.handle.emit_to(
            "main",
            "draft",
            json!({"draft":draft,"inserted":inserted,"engine":label,"recognitionMs":recognition_ms,"writingMs":writing_ms,"keyMs":key_ms,"id":id}),
        );
        // Only a committed session can update usage. Keep disk IO off the delivery path.
        if let Some(entry) = entry {
            let root = self.root.clone();
            let handle = self.handle.clone();
            let history = self.history.clone();
            let pending = history.pending(plan.cfg.keep_history, draft, label);
            let days = plan.cfg.history_days;
            tauri::async_runtime::spawn_blocking(move || {
                if let Some(item) = pending {
                    let ok = history.append(item, days).is_ok();
                    let _ = handle.emit_to("main", "history-changed", ok);
                }
                let saved = usage::record(&root, entry).is_ok();
                let _ = handle.emit_to("main", "usage-changed", saved);
            });
        }
        if !inserted {
            show(&self.handle);
        }
    }
    fn apply_learned(&self, original: &str, edited: &str) -> Result<LearnResult> {
        let learned = voice::learn::learn(original, edited)
            .ok_or_else(|| anyhow!("Could not align correction with original text"))?;
        let mut added = Vec::new();
        if !learned.terms.is_empty() {
            let mut cfg = self.config.lock().unwrap();
            let (updated, newly_added) = voice::learn::merge_terms(&cfg.dictionary, &learned.terms);
            if !newly_added.is_empty() {
                cfg.dictionary = updated;
                cfg.save(&self.root)?;
                added = newly_added;
            }
        }
        if !added.is_empty() {
            let _ = self.handle.emit_to("main", "refresh", ());
        }
        Ok(LearnResult {
            changed: learned.changed,
            added,
            pairs: learned.pairs,
            corrected: learned.corrected,
        })
    }
    fn learn_from_frontmost(&self) -> Result<LearnResult> {
        let edited = platform::grab_text()
            .ok_or_else(|| anyhow!("No edited text found in the active app"))?;
        let candidates = self.recent.lock().unwrap().clone();
        let best = candidates
            .into_iter()
            .map(|orig| (voice::learn::similarity(&orig, &edited), orig))
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .filter(|(score, _)| *score >= 0.5)
            .ok_or_else(|| anyhow!("No matching recent dictation found"))?;
        self.apply_learned(&best.1, &edited)
    }
}
fn expire_history(app: &App) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let days = app.config.lock().unwrap().history_days;
        let result = app.history.expire(days);
        if !matches!(result, Ok(0)) {
            let _ = app
                .handle
                .emit_to("main", "history-changed", result.is_ok());
        }
    });
}
#[tauri::command]
async fn history_page(
    app: State<'_, App>,
    query: String,
    before: Option<i64>,
) -> Response<history::Page> {
    let store = app.history.clone();
    let days = app.config.lock().unwrap().history_days;
    tauri::async_runtime::spawn_blocking(move || store.page(days, &query, before))
        .await
        .map_err(err)?
        .map_err(err)
}
#[tauri::command]
async fn delete_history(app: State<'_, App>, id: i64) -> Response<()> {
    let store = app.history.clone();
    tauri::async_runtime::spawn_blocking(move || store.remove(Some(id)))
        .await
        .map_err(err)?
        .map_err(err)
}
#[tauri::command]
async fn clear_history(app: State<'_, App>) -> Response<()> {
    let store = app.history.clone();
    tauri::async_runtime::spawn_blocking(move || store.remove(None))
        .await
        .map_err(err)?
        .map_err(err)
}
#[tauri::command]
async fn dictation_usage(app: State<'_, App>) -> Response<usage::Usage> {
    let root = app.root.clone();
    tauri::async_runtime::spawn_blocking(move || usage::read(&root))
        .await
        .map_err(err)?
        .map_err(err)
}
#[tauri::command]
fn status(app: State<App>) -> Value {
    app.status()
}
#[tauri::command]
fn retry_edit(app: State<App>, id: u64) -> Response<()> {
    let cfg = app.cfg();
    if cfg.write_id.is_empty() {
        return Err("Choose a writing model".into());
    }
    let mut c = app.current.lock().unwrap();
    let retry = c
        .failed
        .as_ref()
        .filter(|r| r.id == id)
        .cloned()
        .ok_or("Expired result")?;
    let session = c.session.start().ok_or("Dictation busy")?;
    c.session.advance(session, Stage::Recognizing);
    c.target = None;
    let plan = Plan {
        cfg,
        engine: None,
        label: retry.label.clone(),
    };
    app.escape(true);
    app.inner().launch(&mut c, plan, Input::Retry(retry));
    Ok(())
}

#[tauri::command]
fn learn_correction(app: State<App>, original: String, edited: String) -> Response<LearnResult> {
    app.apply_learned(&original, &edited).map_err(err)
}
#[tauri::command]
async fn learn_from_app(app: State<'_, App>) -> Response<LearnResult> {
    let app = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || app.learn_from_frontmost())
        .await
        .map_err(err)?
        .map_err(err)
}
#[tauri::command]
fn clear_failed(app: State<App>, id: u64) {
    let mut c = app.current.lock().unwrap();
    if c.failed.as_ref().is_some_and(|r| r.id == id) {
        c.failed = None;
    }
}

#[tauri::command]
fn action(app: State<App>, name: String) -> Response<()> {
    match name.as_str() {
        "toggle" => app.inner().toggle(true),
        "cancel" => app.cancel(None, ""),
        "grant" => {
            platform::permissions(true);
        }
        "pause" => app.paused.store(true, Ordering::Relaxed),
        "prepare" => app.inner().prepare(),
        "unload" => {
            let _ = app.pool.release(0);
        }
        _ => return Err("Unsupported action".into()),
    };
    Ok(())
}
#[tauri::command]
fn devices() -> Vec<String> {
    mic::devices()
}
#[tauri::command]
fn copy_text(text: String) -> Response<()> {
    // Retain ownership of the selection for X11 until the next copy.
    thread_local! {static CLIP:std::cell::RefCell<Option<arboard::Clipboard>>=const{std::cell::RefCell::new(None)};}
    CLIP.with(|cell| {
        let mut clip = cell.borrow_mut();
        if clip.is_none() {
            *clip = Some(arboard::Clipboard::new().map_err(err)?);
        }
        clip.as_mut().unwrap().set_text(text).map_err(err)
    })
}
#[tauri::command]
async fn pick_model(handle: AppHandle) -> Option<String> {
    handle
        .dialog()
        .file()
        .blocking_pick_folder()?
        .into_path()
        .ok()
        .map(|p| p.to_string_lossy().into_owned())
}
#[tauri::command]
async fn replay(app: State<'_, App>) -> Response<()> {
    let Some(file) = app
        .handle
        .dialog()
        .file()
        .add_filter("WAV", &["wav"])
        .blocking_pick_file()
    else {
        return Ok(());
    };
    let path = file.into_path().map_err(err)?;
    let samples = tauri::async_runtime::spawn_blocking(move || mic::read_wav(path))
        .await
        .map_err(err)?
        .map_err(err)?;
    let a = app.inner().clone();
    app.handle
        .run_on_main_thread(move || {
            if let Err(e) = a.start(true, Some(samples)) {
                a.notify("error", &err(e))
            }
        })
        .map_err(err)
}
#[tauri::command]
async fn downloaded_models(app: State<'_, App>) -> Response<Vec<hub::Installed>> {
    let root = app.root.clone();
    tauri::async_runtime::spawn_blocking(move || hub::installed(&root))
        .await
        .map_err(err)
}
#[tauri::command]
async fn remove_model(app: State<'_, App>, id: String) -> Response<()> {
    let app = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _changes = app.model_changes.lock().unwrap();
        let current = app.current.lock().unwrap();
        if current.session.stage() != Stage::Idle || app.downloading.swap(true, Ordering::SeqCst) {
            return Err("Finish dictation or download first / 请先结束听写或下载".into());
        }
        let result = hub::remove(&app.root, &id, &mut app.config.lock().unwrap());
        app.downloading.store(false, Ordering::SeqCst);
        result.map_err(err)
    })
    .await
    .map_err(err)?
}
#[tauri::command]
async fn apple_available(app: State<'_, App>) -> Response<bool> {
    if !cfg!(target_os = "macos") {
        return Ok(false);
    }
    let Ok(engine) = models::engine(&app.root, &app.cfg(), true) else {
        return Ok(false);
    };
    // The Apple worker checks installed system assets before reading any audio.
    Ok(app.pool.ready(&engine)
        || matches!(
            tokio::time::timeout(Duration::from_secs(4), voice::worker::Worker::open(engine)).await,
            Ok(Ok(_))
        ))
}
#[tauri::command]
async fn list_ollama() -> Response<Vec<String>> {
    ollama::list().await.map_err(err)
}
#[tauri::command]
async fn install(app: State<'_, App>, kind: String, source: Option<hub::Source>) -> Response<()> {
    if app.downloading.swap(true, Ordering::SeqCst) {
        return Err("Download in progress".into());
    }
    app.paused.store(false, Ordering::Relaxed);
    let notify = |n: u64| {
        let _ = app.handle.emit_to("main", "progress", n);
    };
    let result = if let (Some(id), Some(source)) = (kind.strip_prefix("hub/"), source) {
        hub::download(app.root.clone(), id, source, &app.paused, notify).await
    } else if let Some(name) = kind.strip_prefix("ollama/") {
        ollama::pull(name, &app.paused, notify).await
    } else {
        models::download(app.root.clone(), kind, &app.paused, notify).await
    };
    app.downloading.store(false, Ordering::SeqCst);
    result.map_err(err)?;
    app.inner().prepare();
    Ok(())
}
#[tauri::command]
fn capture_shortcut(app: State<App>, active: bool) -> Response<()> {
    if active && app.current.lock().unwrap().session.stage() != Stage::Idle {
        return Err("Finish dictation first / 请先结束听写".into());
    }
    app.capturing.store(active, Ordering::SeqCst);
    Ok(())
}
#[tauri::command]
fn save(
    app: State<App>,
    config: Settings,
    keys: std::collections::HashMap<String, String>,
    retry_shortcut: Option<bool>,
) -> Response<Value> {
    let _changes = app.model_changes.lock().unwrap();
    config.validate().map_err(err)?;
    if app.current.lock().unwrap().session.stage() != Stage::Idle {
        return Err("Finish dictation first".into());
    }
    let old = app.cfg();
    let shortcut = config.shortcut.parse::<Shortcut>().map_err(err)?;
    if shortcut.mods.is_empty() || shortcut.key == Code::Escape {
        return Err("Use a shortcut with a modifier".into());
    }
    let registered = app.registered.load(Ordering::Relaxed);
    let changed = (!registered && retry_shortcut.unwrap_or(false))
        || old.shortcut.parse::<Shortcut>().ok() != Some(shortcut);

    if changed && !wayland() {
        app.handle
            .global_shortcut()
            .register(shortcut)
            .map_err(|_| {
                if config.ui_lang == "en" {
                    "Shortcut unavailable. Try another combination."
                } else {
                    "快捷键可能已被占用，请换一个组合。"
                }
            })?;
    }
    let persist = || -> Result<()> {
        for (id, key) in &keys {
            app.vault.write(config.find(id)?, key.trim())?
        }
        config.save(&app.root)
    };
    if let Err(e) = persist() {
        if changed && !wayland() {
            let _ = app.handle.global_shortcut().unregister(shortcut);
        }
        return Err(err(e));
    }
    if changed && !wayland() {
        if registered {
            let _ = app
                .handle
                .global_shortcut()
                .unregister(old.shortcut.as_str());
        }
        app.registered.store(true, Ordering::Relaxed)
    }
    for c in &old.connections {
        if config.find(&c.id).map_or(true, |n| {
            n.protocol != c.protocol || n.url().ok() != c.url().ok()
        }) {
            let _ = app.vault.write(c, "");
        }
    }
    let reload = config.engine != old.engine
        || (config.engine == "custom" && config.custom_path != old.custom_path);
    let prepare = reload
        || (config.fallback_apple
            && !old.fallback_apple
            && matches!(config.engine.as_str(), "qwen" | "qwenLarge"));
    let retention_changed = old.history_days != config.history_days;
    *app.config.lock().unwrap() = config;
    if retention_changed {
        expire_history(app.inner());
    }
    if reload {
        app.pool.release(0);
    }
    if prepare {
        app.inner().prepare();
    }
    Ok(app.status())
}
#[tauri::command]
async fn test_connection(
    app: State<'_, App>,
    connection: Connection,
    key: Option<String>,
) -> Response<String> {
    let k = match key {
        Some(s) => Arc::new(zeroize::Zeroizing::new(s)),
        None => app.vault.read(&connection, true).await.map_err(err)?,
    };
    if connection.protocol == Protocol::Transcription {
        connection
            .speech(k.as_str(), &vec![0; 16000], "")
            .await
            .map_err(err)?;
        Ok("HTTP OK".into())
    } else {
        let result = writing::compose(
            "Um, let's meet on Tuesday, sorry, Wednesday.".into(),
            Some((&connection, k.as_str())),
            "",
            30,
        )
        .await;
        match result.fallback {
            Some(reason) => Err(reason),
            None => Ok(result.text),
        }
    }
}
fn main() {
    let mut builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|h, args, _| {
            if args.iter().any(|s| s == "--toggle") {
                let a = h.state::<App>().inner().clone();
                let _ = h.run_on_main_thread(move || a.toggle(false));
            } else {
                show(h)
            }
        }))
        .plugin(tauri_plugin_dialog::init());
    if !wayland() {
        builder = builder.plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|h, key, event| {
                    let a = h.state::<App>().inner().clone();
                    // The OS can consume the current binding before WebKit sees it.
                    // During capture, reflect it to the recorder without dictating.
                    if a.capturing.load(Ordering::SeqCst) {
                        if event.state() == ShortcutState::Pressed {
                            let _ = h.emit_to("main", "current-shortcut", a.cfg().shortcut);
                        }
                        return;
                    }
                    let escape = key.key == Code::Escape;
                    let down = event.state() == ShortcutState::Pressed;
                    let _ = h.run_on_main_thread(move || {
                        if escape {
                            if down {
                                a.cancel(None, "")
                            }
                        } else if a.cfg().hold {
                            if down {
                                if a.current.lock().unwrap().session.stage() == Stage::Idle {
                                    a.toggle(false)
                                }
                            } else {
                                a.stop(None)
                            }
                        } else if down {
                            a.toggle(false)
                        }
                    });
                })
                .build(),
        );
    }
    builder
        .invoke_handler(tauri::generate_handler![
            status,
            dictation_usage,
            history_page,
            delete_history,
            clear_history,
            hub::inspect_model,
            hub::search::search_models,
            capture_shortcut,
            downloaded_models,
            remove_model,
            action,
            retry_edit,
            learn_correction,
            learn_from_app,
            clear_failed,
            save,
            test_connection,
            copy_text,
            pick_model,
            devices,
            replay,
            apple_available,
            list_ollama,
            install
        ])
        .setup(|app| {
            let h = app.handle().clone();
            let root = h.path().app_data_dir()?;
            let cfg = Settings::load(&root)?;
            let a = Arc::new(Controller {
                handle: h.clone(),
                history: history::Store::new(&root),
                vault: credentials::Vault::new(&root),
                root,
                config: Mutex::new(cfg.clone()),
                current: Mutex::default(),
                recent: Mutex::default(),
                model_changes: Mutex::default(),
                pool: Default::default(),
                warm_error: Mutex::default(),
                last: Mutex::new(json!({"phase":"idle","message":""})),
                registered: AtomicBool::new(false),
                capturing: AtomicBool::new(false),
                downloading: AtomicBool::new(false),
                paused: AtomicBool::new(false),
            });
            app.manage(a.clone());
            let w = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("Murmink")
                .inner_size(1020., 720.)
                .min_inner_size(800., 600.)
                .build()?;
            let window = w.clone();
            w.on_window_event(move |e| {
                if matches!(
                    e,
                    tauri::WindowEvent::Focused(false) | tauri::WindowEvent::CloseRequested { .. }
                ) {
                    window
                        .state::<App>()
                        .capturing
                        .store(false, Ordering::SeqCst);
                }
                if let tauri::WindowEvent::CloseRequested { api, .. } = e {
                    api.prevent_close();
                    let _ = window.hide();
                }
            });
            let hud = WebviewWindowBuilder::new(app, "hud", WebviewUrl::App("index.html".into()))
                .title("Dictation")
                .inner_size(218., 44.)
                .decorations(false)
                .resizable(false)
                .focused(false)
                .focusable(false)
                .always_on_top(true)
                .visible(false)
                .transparent(true)
                .shadow(false)
                .skip_taskbar(true)
                .build()?;
            let _ = hud.set_ignore_cursor_events(true);
            position_hud(&h, &hud);
            let open = MenuItem::with_id(app, "open", "Murmink", true, None::<&str>)?;
            let toggle = MenuItem::with_id(app, "toggle", "Start / Stop", true, None::<&str>)?;
            #[cfg(target_os = "macos")]
            let learn =
                MenuItem::with_id(app, "learn", "Learn last correction", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            #[cfg(target_os = "macos")]
            let menu = Menu::with_items(app, &[&open, &toggle, &learn, &quit])?;
            #[cfg(not(target_os = "macos"))]
            let menu = Menu::with_items(app, &[&open, &toggle, &quit])?;
            #[cfg(target_os = "macos")]
            let tray = TrayIconBuilder::new().icon_templated(tauri::image::Image::from_bytes(
                include_bytes!("../icons/menubar.png"),
            )?);
            #[cfg(not(target_os = "macos"))]
            let tray = TrayIconBuilder::new().icon(app.default_window_icon().unwrap().clone());
            tray.menu(&menu)
                .on_menu_event(|h, e| match e.id().as_ref() {
                    "open" => show(h),
                    "quit" => h.exit(0),
                    "toggle" => h.state::<App>().inner().toggle(false),
                    "learn" => {
                        let a = h.state::<App>().inner().clone();
                        tauri::async_runtime::spawn_blocking(move || {
                            let _ = a.learn_from_frontmost();
                        });
                    }
                    _ => (),
                })
                .build(app)?;
            if !wayland() {
                a.registered.store(
                    h.global_shortcut().register(cfg.shortcut.as_str()).is_ok(),
                    Ordering::Relaxed,
                );
            }
            a.prepare();
            let cleanup = a.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    expire_history(&cleanup);
                    tokio::time::sleep(Duration::from_secs(3600)).await;
                }
            });
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(30)).await;
                    let mins = a.cfg().unload_minutes;
                    if mins > 0 && a.pool.release(mins) {
                        let _ = a.handle.emit_to("main", "refresh", ());
                    }
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("desktop startup")
        .run(|_app, _event| {
            #[cfg(target_os = "macos")]
            if matches!(_event, tauri::RunEvent::Reopen { .. }) {
                show(_app)
            }
        });
}
