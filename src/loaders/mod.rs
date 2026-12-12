mod obj;
#[cfg(feature = "step")]
mod step;
pub mod stl;
mod threemf;

use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};

use crate::document::Stamp;
use crate::edit::Bounds;
use crate::mesh::Mesh;

/// File extensions the viewer can open.
pub const EXTENSIONS: &[&str] = &[
    "stl",
    "obj",
    "3mf",
    #[cfg(feature = "step")]
    "step",
    #[cfg(feature = "step")]
    "stp",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Stl,
    Obj,
    ThreeMf,
    #[cfg(feature = "step")]
    Step,
}

pub struct LoadedModel {
    /// The geometry, moved so that the centre of its bounding box is the origin.
    pub mesh: Mesh,
    pub format: Format,
    /// Bounding box before the move, in file coordinates.
    pub bounds: Bounds,
    pub stamp: Stamp,
    /// Whether the format conventionally uses +Y as the up axis.
    pub y_up: bool,
    pub parse_time: Duration,
}

pub fn load(path: &Path) -> Result<LoadedModel> {
    let start = Instant::now();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    // Taken before reading, so a change made meanwhile is noticed when saving.
    let stamp = Stamp::of(path)?;
    let data = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;

    let (mut mesh, format) = match ext.as_str() {
        "stl" => (stl::load(&data)?, Format::Stl),
        "obj" => (obj::load(&data)?, Format::Obj),
        "3mf" => (threemf::load(&data)?, Format::ThreeMf),
        #[cfg(feature = "step")]
        "step" | "stp" => (step::load(&data)?, Format::Step),
        #[cfg(not(feature = "step"))]
        "step" | "stp" => bail!("this build was compiled without STEP support"),
        _ => bail!("unsupported file type '.{ext}'"),
    };
    drop(data);

    if mesh.triangle_count() == 0 {
        bail!("the file contains no triangles");
    }
    let bounds = mesh.recenter();
    Ok(LoadedModel {
        mesh,
        format,
        bounds,
        stamp,
        y_up: format == Format::Obj,
        parse_time: start.elapsed(),
    })
}

/// Parses a float from raw bytes (attribute values, tokens).
fn parse_f32(bytes: &[u8]) -> Result<f32> {
    let s = std::str::from_utf8(bytes).context("invalid number")?.trim();
    s.parse()
        .with_context(|| format!("invalid number '{s}'"))
}
