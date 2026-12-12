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
    let unit = millimetres_per_unit(&text);
    for polygon in &polygons {
        append(&mut mesh, polygon, unit);
    }
    Ok(mesh)
}

fn append(mesh: &mut Mesh, polygon: &PolygonMesh, unit: f64) {
    let positions = polygon.positions();
    let normals = polygon.normals();
    let out_normals = mesh.normals.as_mut().unwrap();
    let out_indices = mesh.indices.as_mut().unwrap();
    let mut remap: HashMap<(usize, Option<usize>), u32> = HashMap::new();

    for triangle in polygon.faces().triangle_iter() {
        for v in triangle {
            let index = *remap.entry((v.pos, v.nor)).or_insert_with(|| {
                let p = positions[v.pos] * unit;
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

/// Length unit of the file in millimetres; 1 if it is missing or unknown.
fn millimetres_per_unit(text: &str) -> f64 {
    // Only statements mentioning units matter; whitespace inside them carries no meaning.
    let statements: HashMap<u64, String> = text
        .split(';')
        .filter(|s| s.contains("UNIT"))
        .filter_map(|s| {
            let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
            let (id, body) = s.strip_prefix('#')?.split_once('=')?;
            Some((id.parse().ok()?, body.to_owned()))
        })
        .collect();
    let length = statements
        .values()
        .filter_map(|s| s.split_once("GLOBAL_UNIT_ASSIGNED_CONTEXT((")?.1.split_once(')'))
        .flat_map(|(list, _)| references(list))
        .find_map(|id| length_unit(&statements, id, 0));
    length.filter(|v| v.is_finite() && *v > 0.0).unwrap_or(1.0)
}

fn length_unit(statements: &HashMap<u64, String>, id: u64, depth: usize) -> Option<f64> {
    let s = statements.get(&id)?;
    if depth > 4 || !s.contains("LENGTH_UNIT(") {
        return None;
    }
    if let Some((_, conversion)) = s.split_once("CONVERSION_BASED_UNIT(") {
        // For example 'INCH' = 25.4 of another unit.
        let measure = statements.get(&references(conversion).next()?)?;
        let (value, rest) = measure.split_once("LENGTH_MEASURE(")?.1.split_once(')')?;
        let base = length_unit(statements, references(rest).next()?, depth + 1)?;
        return Some(value.parse::<f64>().ok()? * base);
    }
    let (prefix, _) = s.split_once("SI_UNIT(")?.1.split_once(",.METRE.")?;
    Some(match prefix {
        "$" => 1e3,
        ".KILO." => 1e6,
        ".DECI." => 1e2,
        ".CENTI." => 1e1,
        ".MILLI." => 1.0,
        ".MICRO." => 1e-3,
        ".NANO." => 1e-6,
        _ => return None,
    })
}

/// All `#id` references in a piece of STEP text.
fn references(text: &str) -> impl Iterator<Item = u64> + '_ {
    text.split('#')
        .skip(1)
        .filter_map(|s| s.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok())
}

#[cfg(test)]
mod tests {
    use super::millimetres_per_unit;

    #[test]
    fn length_units() {
        let context = "#1=(GLOBAL_UNIT_ASSIGNED_CONTEXT((#3,#2))REPRESENTATION_CONTEXT('',''));\n\
            #3=(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.));\n";
        let milli = "(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));\n";
        assert_eq!(millimetres_per_unit(&format!("{context}#2={milli}")), 1.0);
        let metre = "#2 = ( LENGTH_UNIT( ) NAMED_UNIT( * ) SI_UNIT( $, .METRE. ) );";
        assert_eq!(millimetres_per_unit(&format!("{context}{metre}")), 1000.0);
        let inch = "#2=(CONVERSION_BASED_UNIT('INCH',#4)LENGTH_UNIT()NAMED_UNIT(#9));\n\
            #4=LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4),#5);\n";
        assert_eq!(millimetres_per_unit(&format!("{context}{inch}#5={milli}")), 25.4);
        assert_eq!(millimetres_per_unit("nothing here"), 1.0);
    }
}
