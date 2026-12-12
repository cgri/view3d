mod obj;
#[cfg(feature = "step")]
mod step;
mod stl;
mod threemf;

use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};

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

pub struct LoadedModel {
    pub mesh: Mesh,
    /// Radius of the bounding sphere around the origin (the mesh is recentred).
    pub radius: f32,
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
    let data = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;

    let (mut mesh, y_up) = match ext.as_str() {
        "stl" => (stl::load(&data)?, false),
        "obj" => (obj::load(&data)?, true),
        "3mf" => (threemf::load(&data)?, false),
        #[cfg(feature = "step")]
        "step" | "stp" => (step::load(&data)?, false),
        #[cfg(not(feature = "step"))]
        "step" | "stp" => bail!("this build was compiled without STEP support"),
        _ => bail!("unsupported file type '.{ext}'"),
    };
    drop(data);

    if mesh.triangle_count() == 0 {
        bail!("the file contains no triangles");
    }
    let radius = mesh.recenter();
    Ok(LoadedModel {
        mesh,
        radius,
        y_up,
        parse_time: start.elapsed(),
    })
}

/// Parses a float from raw bytes (attribute values, tokens).
fn parse_f32(bytes: &[u8]) -> Result<f32> {
    let s = std::str::from_utf8(bytes).context("invalid number")?.trim();
    s.parse()
        .with_context(|| format!("invalid number '{s}'"))
}
