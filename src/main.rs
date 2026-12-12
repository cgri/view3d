// No console window when started from Explorer in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod camera;
mod document;
mod edit;
mod loaders;
mod mesh;
mod renderer;
mod writers;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use camera::{Camera, View};
use document::Document;
use edit::Edit;
use glam::{DVec3, Mat4};
use loaders::{Format, LoadedModel};
use renderer::Renderer;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{CursorIcon, Window, WindowId};

const APP_NAME: &str = "view3d";
const HELP: &str = "O open · drag & drop · left drag orbit · right/middle drag pan · wheel zoom · \
F fit · 0 iso · 1 front · 2 right · 3 top · W edges · U up axis · L lay on face · X/Y/Z rotate · S scale · Ctrl+Z undo · Ctrl+S save";
/// Mouse travel in pixels up to which a press and release counts as a click.
const CLICK_TRAVEL: f64 = 4.0;

enum UserEvent {
    Loaded {
        generation: u64,
        result: Result<LoadedModel, String>,
    },
}

struct Loading {
    path: PathBuf,
    started: Instant,
}

/// What the next input means.
#[derive(PartialEq)]
enum Mode {
    View,
    /// The next click chooses the face to lay the model on.
    PickFace,
    /// A scale factor is being typed.
    Scale(String),
}

struct App {
    proxy: EventLoopProxy<UserEvent>,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    camera: Camera,
    document: Option<Document>,
    mode: Mode,
    loading: Option<Loading>,
    generation: u64,
    /// A model that finished loading before the GPU was ready.
    pending: Option<(u64, Result<LoadedModel, String>)>,
    status: String,
    wireframe: bool,
    cursor: Option<PhysicalPosition<f64>>,
    orbiting: bool,
    panning: bool,
    /// Where the left button went down, until the mouse moves too far for a click.
    press: Option<PhysicalPosition<f64>>,
    modifiers: ModifiersState,
}

impl App {
    fn new(proxy: EventLoopProxy<UserEvent>) -> Self {
        Self {
            proxy,
            window: None,
            renderer: None,
            camera: Camera::new(),
            document: None,
            mode: Mode::View,
            loading: None,
            generation: 0,
            pending: None,
            status: format!("{APP_NAME} — {HELP}"),
            wireframe: false,
            cursor: None,
            orbiting: false,
            panning: false,
            press: None,
            modifiers: ModifiersState::empty(),
        }
    }

    /// Parses the file on a worker thread; the window stays responsive meanwhile.
    fn start_load(&mut self, path: PathBuf) {
        self.generation += 1;
        let generation = self.generation;
        let name = file_name(&path);
        self.set_mode(Mode::View);
        self.loading = Some(Loading {
            path: path.clone(),
            started: Instant::now(),
        });
        self.set_status(format!("Loading {name}… — {APP_NAME}"));

        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let result = loaders::load(&path).map_err(|e| format!("{e:#}"));
            let _ = proxy.send_event(UserEvent::Loaded { generation, result });
        });
    }

    fn finish_load(&mut self, generation: u64, result: Result<LoadedModel, String>) {
        if generation != self.generation {
            return; // superseded by a newer request
        }
        let Some(renderer) = &mut self.renderer else {
            self.pending = Some((generation, result));
            return;
        };
        let loading = self.loading.take();
        let path = loading.as_ref().map(|l| l.path.clone()).unwrap_or_default();
        let name = file_name(&path);

        let result = result.and_then(|model| {
            if let Err(e) = renderer.upload(&model.mesh) {
                self.document = None; // the previous model is gone from the GPU
                return Err(format!("{e:#}"));
            }
            Ok(model)
        });
        match result {
            Ok(model) => {
                let total = loading.map_or(model.parse_time, |l| l.started.elapsed());
                self.camera.y_up = model.y_up;
                self.document = Some(Document::new(path, model));
                self.sync_camera();
                self.camera.set_view(View::Iso, self.aspect());
                self.show_document(&format!("loaded in {} ms", total.as_millis()));
            }
            Err(error) => {
                eprintln!("{name}: {error}");
                self.set_status(format!("Error loading {name}: {error} — {APP_NAME}"));
            }
        }
        self.request_redraw();
    }

    /// Shows the current edit.
    fn sync_camera(&mut self) {
        if let Some(doc) = &self.document {
            self.camera.edit = Mat4::from(doc.view_transform().as_affine3a());
            self.camera.radius = doc.radius();
        }
    }

    /// Describes the model in the title bar, followed by an optional note.
    fn show_document(&mut self, note: &str) {
        let Some(doc) = &self.document else {
            return;
        };
        let mut title = format!(
            "{}{} — {} — {} triangles",
            if doc.is_dirty() { "*" } else { "" },
            file_name(&doc.path),
            format_size(doc.size(), doc.format),
            group_digits(doc.mesh.triangle_count())
        );
        if !note.is_empty() {
            title += &format!(" — {note}");
        }
        self.set_status(format!("{title} — {APP_NAME}"));
    }

    fn set_mode(&mut self, mode: Mode) {
        if let Some(window) = &self.window {
            window.set_cursor(if mode == Mode::PickFace {
                CursorIcon::Crosshair
            } else {
                CursorIcon::Default
            });
        }
        self.mode = mode;
    }

    fn apply_edit(&mut self, change: impl FnOnce(Edit) -> Edit) {
        if let Some(doc) = &mut self.document {
            let edit = change(doc.edit());
            doc.apply(edit);
            self.sync_camera();
            self.show_document("");
            self.request_redraw();
        }
    }

    fn undo(&mut self) {
        let Some(doc) = &mut self.document else {
            return;
        };
        let scale = doc.edit().scale;
        if !doc.undo() {
            return self.show_document("nothing to undo");
        }
        let rescaled = doc.edit().scale != scale;
        self.sync_camera();
        if rescaled {
            self.camera.fit(self.aspect());
        }
        self.show_document("");
        self.request_redraw();
    }

    fn pick_face(&mut self, position: PhysicalPosition<f64>) {
        let (Some(window), Some(doc)) = (&self.window, &self.document) else {
            return;
        };
        let size = window.inner_size();
        let x = 2.0 * position.x / f64::from(size.width.max(1)) - 1.0;
        let y = 1.0 - 2.0 * position.y / f64::from(size.height.max(1));
        let (origin, direction) = self.camera.ray(x as f32, y as f32, self.aspect());
        // A click beside the model keeps the mode active.
        if let Some(normal) = doc.mesh.pick(origin, direction) {
            let down = if self.camera.y_up { DVec3::NEG_Y } else { DVec3::NEG_Z };
            self.set_mode(Mode::View);
            self.apply_edit(|edit| edit.laid_on(normal, down));
        }
    }

    fn show_scale_input(&mut self) {
        let (Mode::Scale(input), Some(doc)) = (&self.mode, &self.document) else {
            return;
        };
        let preview = match edit::parse_scale(input) {
            Some(factor) => format_size(doc.size() * factor, doc.format),
            None => "type a factor (1.5) or percentage (150%)".to_owned(),
        };
        self.set_status(format!(
            "Scale: {input}_ → {preview} — Enter apply · Esc cancel — {APP_NAME}"
        ));
    }

    /// Handles a key while a scale factor is being typed.
    fn scale_key(&mut self, key: &Key) {
        let Mode::Scale(input) = &mut self.mode else {
            return;
        };
        match key {
            Key::Named(NamedKey::Escape) => {
                self.set_mode(Mode::View);
                return self.show_document("");
            }
            Key::Named(NamedKey::Enter) => {
                if let Some(factor) = edit::parse_scale(input) {
                    self.set_mode(Mode::View);
                    self.apply_edit(|edit| edit.scaled(factor));
                    self.camera.fit(self.aspect());
                }
                return;
            }
            Key::Named(NamedKey::Backspace) => {
                input.pop();
            }
            Key::Character(c) if input.len() < 16 => {
                input.extend(c.chars().filter(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '%')));
            }
            _ => {}
        }
        self.show_scale_input();
    }

    /// Saves into the open file, or asks for a target if that is not possible.
    fn save(&mut self, save_as: bool) {
        let Some(doc) = &self.document else {
            return;
        };
        let target = if save_as || !doc.can_save_in_place() {
            let formats = doc.save_formats();
            let stem = doc.path.file_stem().unwrap_or_default().to_string_lossy();
            let mut dialog = rfd::FileDialog::new()
                .set_title("Save model as")
                .set_file_name(format!("{stem}.{}", formats[0]));
            for ext in formats {
                dialog = dialog.add_filter(format!("{} model", ext.to_uppercase()), &[ext]);
            }
            // The dialog needs an absolute directory, but the path may come from the command line.
            if let Some(dir) = std::path::absolute(&doc.path).ok().as_deref().and_then(Path::parent) {
                dialog = dialog.set_directory(dir);
            }
            if let Some(window) = &self.window {
                dialog = dialog.set_parent(window.as_ref());
            }
            match dialog.save_file() {
                Some(path) => path,
                None => return,
            }
        } else if doc.matches_disk() {
            return self.show_document("no changes to save");
        } else {
            let question = format!("Overwrite {} with the edited model?", file_name(&doc.path));
            if !self.confirm(&question) {
                return;
            }
            doc.path.clone()
        };

        let y_up = self.camera.y_up;
        self.set_status(format!("Saving {}… — {APP_NAME}", file_name(&target)));
        let Some(doc) = &mut self.document else {
            return;
        };
        let note = match doc.save(&target, y_up) {
            Ok(()) => format!("saved {}", file_name(&target)),
            Err(error) => {
                self.show_error(&format!("The model was not saved.\n\n{error:#}"));
                "not saved".to_owned()
            }
        };
        self.show_document(&note);
    }

    /// Asks before throwing away unsaved edits.
    fn may_discard(&self) -> bool {
        !self.document.as_ref().is_some_and(Document::is_dirty)
            || self.confirm("Discard the unsaved changes to this model?")
    }

    fn confirm(&self, question: &str) -> bool {
        self.message(question)
            .set_level(rfd::MessageLevel::Warning)
            .set_buttons(rfd::MessageButtons::YesNo)
            .show()
            == rfd::MessageDialogResult::Yes
    }

    fn show_error(&self, message: &str) {
        self.message(message).set_level(rfd::MessageLevel::Error).show();
    }

    fn message(&self, text: &str) -> rfd::MessageDialog {
        let dialog = rfd::MessageDialog::new().set_title(APP_NAME).set_description(text);
        match &self.window {
            Some(window) => dialog.set_parent(window.as_ref()),
            None => dialog,
        }
    }

    /// Opens a file chosen by the user, replacing the current model.
    fn open(&mut self, path: PathBuf) {
        if self.may_discard() {
            self.start_load(path);
        }
    }

    fn open_dialog(&mut self) {
        let mut dialog = rfd::FileDialog::new()
            .set_title("Open 3D model")
            .add_filter("3D models", loaders::EXTENSIONS);
        if let Some(window) = &self.window {
            dialog = dialog.set_parent(window.as_ref());
        }
        if let Some(path) = dialog.pick_file() {
            self.open(path);
        }
    }

    fn set_status(&mut self, status: String) {
        if let Some(window) = &self.window {
            window.set_title(&status);
        }
        self.status = status;
    }

    fn request_redraw(&self) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn aspect(&self) -> f32 {
        self.renderer.as_ref().map_or(1.0, Renderer::aspect)
    }

    fn key_pressed(&mut self, key: &Key, event_loop: &ActiveEventLoop) {
        if matches!(self.mode, Mode::Scale(_)) {
            return self.scale_key(key);
        }
        // While another file loads, the current model is about to be replaced.
        let editable = self.document.is_some() && self.loading.is_none();
        let shift = self.modifiers.shift_key();
        if self.modifiers.control_key() {
            if let Key::Character(c) = key {
                match c.to_lowercase().as_str() {
                    "o" => self.open_dialog(),
                    "s" if editable => self.save(shift),
                    "z" if editable => self.undo(),
                    _ => {}
                }
            }
            return;
        }
        let aspect = self.aspect();
        let quarter = if shift { -90.0 } else { 90.0 };
        match key {
            Key::Named(NamedKey::Escape) if self.mode == Mode::PickFace => {
                self.set_mode(Mode::View);
                self.show_document("");
            }
            Key::Named(NamedKey::Escape) => {
                if self.may_discard() {
                    event_loop.exit();
                }
            }
            Key::Character(c) => match c.to_lowercase().as_str() {
                "x" if editable => self.apply_edit(|e| e.rotated(DVec3::X, quarter)),
                "y" if editable => self.apply_edit(|e| e.rotated(DVec3::Y, quarter)),
                "z" if editable => self.apply_edit(|e| e.rotated(DVec3::Z, quarter)),
                "l" if editable => {
                    self.set_mode(Mode::PickFace);
                    self.show_document("click the face to lay the model on · Esc cancel");
                }
                "s" if editable => {
                    self.set_mode(Mode::Scale(String::new()));
                    self.show_scale_input();
                }
                "o" => self.open_dialog(),
                "f" => self.camera.fit(aspect),
                "0" => self.camera.set_view(View::Iso, aspect),
                "1" => self.camera.set_view(View::Front, aspect),
                "2" => self.camera.set_view(View::Right, aspect),
                "3" => self.camera.set_view(View::Top, aspect),
                "w" => {
                    if self.renderer.as_ref().is_some_and(Renderer::supports_wireframe) {
                        self.wireframe = !self.wireframe;
                    } else {
                        eprintln!("this GPU cannot draw wireframes");
                    }
                }
                "u" => {
                    self.camera.y_up = !self.camera.y_up;
                    self.camera.set_view(View::Iso, aspect);
                }
                _ => return,
            },
            _ => return,
        }
        self.request_redraw();
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title(&self.status)
            .with_inner_size(LogicalSize::new(1280.0, 800.0))
            .with_visible(false); // shown after the first frame, so it never flashes white
        #[cfg(windows)]
        let attributes = {
            use winit::platform::windows::IconExtWindows;
            // Icon resource 1 is embedded by build.rs.
            attributes.with_window_icon(winit::window::Icon::from_resource(1, None).ok())
        };
        let window = match event_loop.create_window(attributes) {
            Ok(w) => Arc::new(w),
            Err(e) => return fatal(event_loop, &format!("cannot create window: {e}")),
        };
        let renderer = match Renderer::new(window.clone()) {
            Ok(r) => r,
            Err(e) => return fatal(event_loop, &format!("cannot initialise graphics: {e:#}")),
        };
        self.window = Some(window.clone());
        self.renderer = Some(renderer);
        if let Some((generation, result)) = self.pending.take() {
            self.finish_load(generation, result);
        }
        let aspect = self.aspect();
        if let Some(renderer) = &mut self.renderer {
            renderer.render(&self.camera.uniforms(aspect), self.wireframe);
        }
        window.set_visible(true);
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Loaded { generation, result } => self.finish_load(generation, result),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                if self.may_discard() {
                    event_loop.exit();
                }
            }
            WindowEvent::Resized(size) => {
                if let Some(renderer) = &mut self.renderer {
                    renderer.resize(size.width, size.height);
                }
                self.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                let aspect = self.aspect();
                if let Some(renderer) = &mut self.renderer {
                    renderer.render(&self.camera.uniforms(aspect), self.wireframe);
                }
            }
            WindowEvent::DroppedFile(path) => self.open(path),
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::KeyboardInput { event, .. }
                // Holding a key must not keep rotating, but may keep deleting typed digits.
                if event.state == ElementState::Pressed
                    && (!event.repeat || matches!(self.mode, Mode::Scale(_))) =>
            {
                self.key_pressed(&event.logical_key, event_loop);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let pressed = state == ElementState::Pressed;
                if button == MouseButton::Left {
                    if pressed {
                        self.press = self.cursor;
                    } else if let (Some(position), Mode::PickFace) = (self.press.take(), &self.mode) {
                        self.pick_face(position);
                    }
                }
                match button {
                    MouseButton::Left if pressed && self.modifiers.shift_key() => self.panning = true,
                    MouseButton::Left => {
                        self.orbiting = pressed;
                        if !pressed {
                            self.panning = false;
                        }
                    }
                    MouseButton::Right | MouseButton::Middle => self.panning = pressed,
                    _ => {}
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(last) = self.cursor {
                    let (dx, dy) = ((position.x - last.x) as f32, (position.y - last.y) as f32);
                    let height = self.window.as_ref().map_or(1.0, |w| w.inner_size().height as f32);
                    if self.panning {
                        self.camera.pan(dx, dy, height);
                        self.request_redraw();
                    } else if self.orbiting {
                        self.camera.orbit(dx, dy);
                        self.request_redraw();
                    }
                }
                if let Some(press) = self.press {
                    if (position.x - press.x).hypot(position.y - press.y) > CLICK_TRAVEL {
                        self.press = None; // a drag, not a click
                    }
                }
                self.cursor = Some(position);
            }
            WindowEvent::CursorLeft { .. } => self.cursor = None,
            WindowEvent::MouseWheel { delta, .. } => {
                let steps = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 60.0,
                };
                self.camera.zoom(steps);
                self.request_redraw();
            }
            _ => {}
        }
    }
}

fn fatal(event_loop: &ActiveEventLoop, message: &str) {
    eprintln!("{message}");
    rfd::MessageDialog::new()
        .set_title(APP_NAME)
        .set_description(message)
        .set_level(rfd::MessageLevel::Error)
        .show();
    event_loop.exit();
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// Formats the dimensions; OBJ files carry no unit, the other formats are in millimetres.
fn format_size(size: DVec3, format: Format) -> String {
    let [x, y, z] = size.to_array().map(|v| {
        let decimals = if v < 0.1 { 5 } else { 2 };
        let text = format!("{v:.decimals$}");
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    });
    let unit = if format == Format::Obj { "" } else { " mm" };
    format!("{x} × {y} × {z}{unit}")
}

fn group_digits(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `view3d --info <files…>`: load without a window and print statistics.
fn print_info(paths: &[String]) -> std::process::ExitCode {
    attach_console();
    let mut ok = true;
    for path in paths {
        match loaders::load(Path::new(path)) {
            Ok(model) => println!(
                "{path}: {} triangles, {} vertices, normals: {}, size {}, parsed in {:.1} ms",
                group_digits(model.mesh.triangle_count()),
                group_digits(model.mesh.positions.len()),
                if model.mesh.normals.is_some() { "yes" } else { "no" },
                format_size(model.bounds.size(), model.format),
                model.parse_time.as_secs_f64() * 1e3
            ),
            Err(e) => {
                ok = false;
                println!("{path}: error: {e:#}");
            }
        }
    }
    if ok {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    }
}

/// Release builds use the GUI subsystem; reattach to the parent console for CLI output.
fn attach_console() {
    #[cfg(all(windows, not(debug_assertions)))]
    {
        extern "system" {
            fn AttachConsole(process_id: u32) -> i32;
        }
        const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
        unsafe {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--info") {
        return print_info(&args[1..]);
    }

    let event_loop = match EventLoop::<UserEvent>::with_user_event().build() {
        Ok(event_loop) => event_loop,
        Err(e) => {
            eprintln!("cannot start: {e}");
            return std::process::ExitCode::FAILURE;
        }
    };
    let mut app = App::new(event_loop.create_proxy());
    // Start parsing before the window and GPU exist: both happen in parallel.
    if let Some(path) = args.first() {
        app.start_load(PathBuf::from(path));
    }
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("{e}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}
