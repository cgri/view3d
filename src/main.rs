// No console window when started from Explorer in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod camera;
mod loaders;
mod mesh;
mod renderer;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use camera::{Camera, View};
use loaders::LoadedModel;
use renderer::Renderer;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Window, WindowId};

const APP_NAME: &str = "view3d";
const HELP: &str = "O open · drag & drop · left drag orbit · right/middle drag pan · wheel zoom · \
F fit · 0 iso · 1 front · 2 right · 3 top · W edges · U up axis";

enum UserEvent {
    Loaded {
        generation: u64,
        result: Result<LoadedModel, String>,
    },
}

struct Loading {
    name: String,
    started: Instant,
}

struct App {
    proxy: EventLoopProxy<UserEvent>,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    camera: Camera,
    loading: Option<Loading>,
    generation: u64,
    /// A model that finished loading before the GPU was ready.
    pending: Option<(u64, Result<LoadedModel, String>)>,
    status: String,
    wireframe: bool,
    cursor: Option<PhysicalPosition<f64>>,
    orbiting: bool,
    panning: bool,
    modifiers: ModifiersState,
}

impl App {
    fn new(proxy: EventLoopProxy<UserEvent>) -> Self {
        Self {
            proxy,
            window: None,
            renderer: None,
            camera: Camera::new(),
            loading: None,
            generation: 0,
            pending: None,
            status: format!("{APP_NAME} — {HELP}"),
            wireframe: false,
            cursor: None,
            orbiting: false,
            panning: false,
            modifiers: ModifiersState::empty(),
        }
    }

    /// Parses the file on a worker thread; the window stays responsive meanwhile.
    fn start_load(&mut self, path: PathBuf) {
        self.generation += 1;
        let generation = self.generation;
        let name = file_name(&path);
        self.loading = Some(Loading {
            name: name.clone(),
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
        let name = loading.as_ref().map_or_else(String::new, |l| l.name.clone());

        let result = result.and_then(|model| {
            renderer.upload(&model.mesh).map_err(|e| format!("{e:#}"))?;
            Ok(model)
        });
        match result {
            Ok(model) => {
                self.camera.radius = model.radius;
                self.camera.y_up = model.y_up;
                self.camera.set_view(View::Iso, renderer.aspect());
                let total = loading.map_or(model.parse_time, |l| l.started.elapsed());
                self.set_status(format!(
                    "{name} — {} triangles — loaded in {} ms — {APP_NAME}",
                    group_digits(model.mesh.triangle_count()),
                    total.as_millis()
                ));
            }
            Err(error) => {
                eprintln!("{name}: {error}");
                self.set_status(format!("Error loading {name}: {error} — {APP_NAME}"));
            }
        }
        self.request_redraw();
    }

    fn open_dialog(&mut self) {
        let mut dialog = rfd::FileDialog::new()
            .set_title("Open 3D model")
            .add_filter("3D models", loaders::EXTENSIONS);
        if let Some(window) = &self.window {
            dialog = dialog.set_parent(window.as_ref());
        }
        if let Some(path) = dialog.pick_file() {
            self.start_load(path);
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
        let aspect = self.aspect();
        match key {
            Key::Named(NamedKey::Escape) => event_loop.exit(),
            Key::Character(c) => match c.to_lowercase().as_str() {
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
            WindowEvent::CloseRequested => event_loop.exit(),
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
            WindowEvent::DroppedFile(path) => self.start_load(path),
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                self.key_pressed(&event.logical_key, event_loop);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let pressed = state == ElementState::Pressed;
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
                "{path}: {} triangles, {} vertices, normals: {}, radius {:.3}, parsed in {:.1} ms",
                group_digits(model.mesh.triangle_count()),
                group_digits(model.mesh.positions.len()),
                if model.mesh.normals.is_some() { "yes" } else { "no" },
                model.radius,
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
