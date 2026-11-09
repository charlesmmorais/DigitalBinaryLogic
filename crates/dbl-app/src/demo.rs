//! Self-check mode for development.
//!
//! `DBL_DEMO=1` opens a throwaway project with a small sample circuit.
//! `DBL_SCREENSHOT=<file.bmp>` also saves a screenshot of the window after a
//! few frames and closes the app, so the UI can be checked without a person.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use dbl_core::project::Project;
use dbl_core::{BitCount, PinState};
use egui::{ColorImage, vec2};

use crate::app::Session;
use crate::editor::{Element, PinGeom};

/// Pending screenshot request.
pub struct Screenshot {
    path: PathBuf,
    frame: u32,
    at: u32,
    done: Arc<AtomicBool>,
    requested: bool,
}

impl Screenshot {
    /// Reads `DBL_SCREENSHOT`.
    pub fn from_env() -> Option<Screenshot> {
        let path = std::env::var_os("DBL_SCREENSHOT")?;
        Some(Screenshot {
            path: PathBuf::from(path),
            frame: 0,
            // DBL_SCREENSHOT_FRAME=<n> waits longer (default: frame 45).
            at: std::env::var("DBL_SCREENSHOT_FRAME")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(45),
            done: Arc::new(AtomicBool::new(false)),
            requested: false,
        })
    }

    /// Call once per frame.
    pub fn tick(&mut self, ctx: &egui::Context) {
        self.frame += 1;
        ctx.request_repaint();
        if self.frame == self.at && !self.requested {
            self.requested = true;
            let path = self.path.clone();
            let done = Arc::clone(&self.done);
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(
                move |img| {
                    if let Err(e) = write_bmp(&path, &img) {
                        eprintln!("screenshot failed: {e}");
                    }
                    done.store(true, Ordering::SeqCst);
                },
            )));
        }
        if self.done.load(Ordering::SeqCst) || self.frame > self.at.saturating_add(600) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

fn write_bmp(path: &Path, img: &ColorImage) -> std::io::Result<()> {
    let [w, h] = img.size;
    let row = (w * 3).div_ceil(4) * 4;
    let data_len = row * h;
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    f.write_all(b"BM")?;
    f.write_all(&((54 + data_len) as u32).to_le_bytes())?;
    f.write_all(&[0; 4])?;
    f.write_all(&54u32.to_le_bytes())?;
    f.write_all(&40u32.to_le_bytes())?;
    f.write_all(&(w as i32).to_le_bytes())?;
    f.write_all(&(h as i32).to_le_bytes())?;
    f.write_all(&1u16.to_le_bytes())?;
    f.write_all(&24u16.to_le_bytes())?;
    f.write_all(&[0; 24])?;
    let pad = vec![0u8; row - w * 3];
    for y in (0..h).rev() {
        for x in 0..w {
            let c = img.pixels.get(y * w + x).copied().unwrap_or_default();
            f.write_all(&[c.b(), c.g(), c.r()])?;
        }
        f.write_all(&pad)?;
    }
    f.flush()
}

fn pin(s: &Session, owner: i32, source: bool, index: usize) -> Option<PinGeom> {
    let id_owner = |p: &PinGeom| matches!(p.owner, Element::SubChip(i) | Element::DevPin(i) if i == owner);
    s.editor
        .pins(&s.project.library)
        .into_iter()
        .filter(|p| id_owner(p) && p.is_source == source)
        .nth(index)
}

fn wire(s: &mut Session, from: (i32, usize), to: (i32, usize)) {
    if let (Some(a), Some(b)) = (pin(s, from.0, true, from.1), pin(s, to.0, false, to.1)) {
        let mid = (a.pos.x + b.pos.x) / 2.0;
        let pts = vec![a.pos, vec2(mid, a.pos.y), vec2(mid, b.pos.y), b.pos];
        s.connect(a.address, b.address, pts, false);
    }
}

/// Opens `DBL_OPEN` (a project folder) and, if set, the chip `DBL_CHIP`.
pub fn open_from_env() -> Option<Session> {
    let dir = std::env::var_os("DBL_OPEN")?;
    let (project, _) = Project::load(Path::new(&dir)).ok()?;
    let mut s = Session::new(project);
    crate::circuits::poll(&mut s);
    if let Some(name) = std::env::var_os("DBL_CHIP").and_then(|n| n.into_string().ok())
        && let Some(c) = s.project.library.get(&name).cloned()
    {
        s.open_chip(c, Some(name));
    }
    if let Ok(q) = std::env::var("DBL_SEARCH") {
        s.menus.set_search(&q);
    }
    if let Some(c) = std::env::var("DBL_CLOCK").ok().and_then(|c| c.parse().ok()) {
        s.runner.lock().sim.steps_per_clock_transition = c;
    }
    if let Ok(script) = std::env::var("DBL_PANEL") {
        run_panel_script(&mut s, &script);
    }
    s.canvas.fit_pending = true;
    Some(s)
}

/// Runs `DBL_PANEL`, a list of panel actions separated by spaces, on the
/// open chip before the window shows:
///
/// - `PIN=value` sets an input pin (decimal or `0x` hex);
/// - `label` presses the BUTTON with that label for two clock cycles, then
///   releases it for two;
/// - `wait=n` runs `n` clock cycles.
///
/// For example, keying a byte into the B8 computer:
/// `DBL_PANEL="ADDR_SW=0 examine DATA_SW=0x80 deposit run wait=200"`.
fn run_panel_script(s: &mut Session, script: &str) {
    let mut shared = s.runner.lock();
    let cycle = u64::from(shared.sim.steps_per_clock_transition.max(1)) * 2;
    let run = |sim: &mut dbl_core::Simulator, cycles: u64| {
        for _ in 0..cycles * cycle {
            sim.step();
        }
    };
    for action in script.split_whitespace() {
        if let Some((name, value)) = action.split_once('=') {
            let v = value
                .strip_prefix("0x")
                .map_or_else(|| value.parse().ok(), |h| u32::from_str_radix(h, 16).ok())
                .unwrap_or(0);
            if name.eq_ignore_ascii_case("wait") {
                run(&mut shared.sim, u64::from(v));
            } else if let Some(p) = s
                .editor
                .chip
                .input_pins
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(name))
            {
                let state = PinState::from_value(v, p.bit_count.get());
                s.inputs.insert(p.id, state);
                shared.sim.set_dev_input(p.id, state);
            }
        } else if let Some(b) = s
            .editor
            .chip
            .sub_chips
            .iter()
            .find(|c| c.label.eq_ignore_ascii_case(action))
        {
            let id = b.id;
            shared.sim.sync();
            if let Some(r) = shared.sim.child(shared.sim.root(), id) {
                shared.sim.set_button(r, true);
                run(&mut shared.sim, 2);
                shared.sim.set_button(r, false);
                run(&mut shared.sim, 2);
            }
        }
    }
}

/// Builds the demo session.
pub fn session() -> Option<Session> {
    let dir = std::env::temp_dir().join(format!("dbl-demo-{}", std::process::id()));
    let project = Project::create(&dir, "Demo").ok()?;
    let mut s = Session::new(project);
    let a = s.place("IN-1", vec2(-4.0, 1.0), None)?;
    let b = s.place("IN-1", vec2(-4.0, -0.5), None)?;
    // AND from two NANDs.
    let min = s.place("NAND", vec2(-1.0, 0.25), None)?;
    let neg = s.place("NAND", vec2(1.0, 0.25), None)?;
    let out = s.place("OUT-1", vec2(3.5, 0.25), None)?;
    wire(&mut s, (a, 0), (min, 0));
    wire(&mut s, (b, 0), (min, 1));
    wire(&mut s, (min, 0), (neg, 0));
    wire(&mut s, (min, 0), (neg, 1));
    wire(&mut s, (neg, 0), (out, 0));
    s.toggle_input(a, 0); // 0 → 1
    s.toggle_input(b, 0); // 0 → 1

    let n = s.place("IN-4", vec2(-4.0, -3.0), None)?;
    let split = s.place("4-1BIT", vec2(-1.0, -3.0), None)?;
    let seg = s.place("7-SEGMENT", vec2(1.5, -3.0), None)?;
    let o4 = s.place("OUT-4", vec2(4.0, -5.0), None)?;
    wire(&mut s, (n, 0), (split, 0));
    for i in 0..4 {
        wire(&mut s, (split, i), (seg, i));
    }
    wire(&mut s, (n, 0), (o4, 0));
    s.inputs.insert(n, PinState::from_value(7, BitCount::B4.get()));
    s.runner.lock().sim.set_dev_input(n, PinState::from_value(7, 4));
    let _ = s.place("CLOCK", vec2(-1.0, 3.0), None)?;
    let led = s.place("LED", vec2(1.0, 3.0), None)?;
    let button = s.place("BUTTON", vec2(-3.5, 3.0), None)?;
    wire(&mut s, (button, 0), (led, 0));
    // DBL_DEMO_PRESS=1 holds the button down, to check its pressed look.
    if std::env::var_os("DBL_DEMO_PRESS").is_some() {
        let mut shared = s.runner.lock();
        if let Some(b) = shared.sim.child(shared.sim.root(), button) {
            shared.sim.set_button(b, true);
        }
    }
    // DBL_DEMO_ROTATE=1 turns the gates and the splitter, to check rotated drawing.
    if std::env::var_os("DBL_DEMO_ROTATE").is_some() {
        s.editor.set_rotation(min, 1);
        s.editor.set_rotation(neg, 2);
        s.editor.set_rotation(split, 3);
    }
    s.editor.dirty = false;
    s.canvas.fit_pending = true;
    Some(s)
}
