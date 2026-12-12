//! STEP (ISO 10303-21) via the truck CAD kernel: parse the B-rep, then tessellate every
//! shell in parallel with a chord tolerance relative to the model size.

use std::collections::HashMap;

use anyhow::{bail, Context, Result};
use rayon::prelude::*;
use truck_meshalgo::prelude::*;
use truck_stepio::r#in::Table;

use crate::mesh::Mesh;

/// Chord tolerance as a fraction of the model's bounding-box diagonal.
const RELATIVE_TOLERANCE: f64 = 0.0005;

pub fn load(data: &[u8]) -> Result<Mesh> {
    let text = String::from_utf8_lossy(data);
    let table = Table::from_step(&text).context("cannot parse STEP file")?;

    let shells: Vec<_> = table
        .shell
        .values()
        .filter_map(|shell| table.to_compressed_shell(shell).ok())
        .collect();
    if shells.is_empty() {
        bail!("STEP file contains no supported solid or surface geometry");
    }

    // Size the tolerance from the B-rep vertices (cheap, no tessellation needed).
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for p in shells.iter().flat_map(|s| s.vertices.iter()) {
        for i in 0..3 {
            min[i] = min[i].min(p[i]);
            max[i] = max[i].max(p[i]);
        }
    }
    let diagonal = (0..3).map(|i| (max[i] - min[i]).powi(2)).sum::<f64>().sqrt();
    let tolerance = if diagonal.is_finite() && diagonal > 0.0 {
        diagonal * RELATIVE_TOLERANCE
    } else {
        0.01
    };

    let polygons: Vec<PolygonMesh> = shells
        .par_iter()
        .map(|shell| shell.robust_triangulation(tolerance).to_polygon())
        .collect();

    let mut mesh = Mesh {
        positions: Vec::new(),
        normals: Some(Vec::new()),
        indices: Some(Vec::new()),
    };
    for polygon in &polygons {
        append(&mut mesh, polygon);
    }
    Ok(mesh)
}

fn append(mesh: &mut Mesh, polygon: &PolygonMesh) {
    let positions = polygon.positions();
    let normals = polygon.normals();
    let out_normals = mesh.normals.as_mut().unwrap();
    let out_indices = mesh.indices.as_mut().unwrap();
    let mut remap: HashMap<(usize, Option<usize>), u32> = HashMap::new();

    for triangle in polygon.faces().triangle_iter() {
        for v in triangle {
            let index = *remap.entry((v.pos, v.nor)).or_insert_with(|| {
                let p = positions[v.pos];
                mesh.positions.push([p.x as f32, p.y as f32, p.z as f32]);
                // A zero normal makes the shader fall back to flat shading.
                let n = v
                    .nor
                    .and_then(|i| normals.get(i))
                    .map_or([0.0; 3], |n| [n.x as f32, n.y as f32, n.z as f32]);
                out_normals.push(n);
                (mesh.positions.len() - 1) as u32
            });
            out_indices.push(index);
        }
    }
}
