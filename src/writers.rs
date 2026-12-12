//! Writing transformed models.

use anyhow::{Context, Result};
use glam::{DAffine3, DMat3, DVec3};
use rayon::prelude::*;

use crate::edit::snap;
use crate::loaders::stl;
use crate::mesh::Mesh;

/// Transforms an STL file. Binary files keep their header and per-facet attribute bytes;
/// ASCII files are converted to binary.
pub fn transform_stl(mut data: Vec<u8>, transform: &DAffine3) -> Result<Vec<u8>> {
    let Some(count) = stl::binary_count(&data) else {
        return mesh_to_stl(&stl::load(&data)?, transform);
    };
    data.truncate(stl::HEADER + count * stl::RECORD);
    data[80..84].copy_from_slice(&(count as u32).to_le_bytes());
    data[stl::HEADER..]
        .par_chunks_exact_mut(stl::RECORD)
        .for_each(|record| {
            let corners = stl::read_corners(record).map(|p| DVec3::from(p.map(f64::from)));
            write_facet(record, corners, transform);
        });
    Ok(data)
}

/// Writes a mesh as binary STL.
pub fn mesh_to_stl(mesh: &Mesh, transform: &DAffine3) -> Result<Vec<u8>> {
    let count = mesh.triangle_count();
    let count_field = u32::try_from(count).context("too many triangles for STL")?;
    let mut data = vec![0u8; stl::HEADER + count * stl::RECORD];
    let title = b"Binary STL written by view3d";
    data[..title.len()].copy_from_slice(title);
    data[80..84].copy_from_slice(&count_field.to_le_bytes());
    data[stl::HEADER..]
        .par_chunks_exact_mut(stl::RECORD)
        .enumerate()
        .for_each(|(i, record)| write_facet(record, mesh.triangle(i), transform));
    Ok(data)
}

fn write_facet(record: &mut [u8], corners: [DVec3; 3], transform: &DAffine3) {
    let [a, b, c] = corners.map(|p| transform.transform_point3(p));
    let normal = (b - a).cross(c - a).normalize_or_zero();
    let values = [normal, a, b, c].into_iter().flat_map(|v| v.to_array());
    let (fields, _attributes) = record.as_chunks_mut::<4>();
    for (field, value) in fields.iter_mut().zip(values) {
        *field = (value as f32).to_le_bytes();
    }
}

/// Transforms the `v` and `vn` lines of an OBJ file and copies everything else unchanged.
pub fn transform_obj(data: &[u8], transform: &DAffine3) -> Result<Vec<u8>> {
    // Normals only need the rotation; the edits never shear or scale unevenly.
    let scale = transform.matrix3.x_axis.length();
    let rotation = DMat3::from_cols_array(&transform.matrix3.to_cols_array().map(|c| c / scale));

    let mut out = Vec::with_capacity(data.len() + data.len() / 8);
    for (line_no, line) in data.split_inclusive(|&b| b == b'\n').enumerate() {
        let start = line.iter().position(|b| !b.is_ascii_whitespace()).unwrap_or(0);
        let keyword_len = line[start..].iter().take_while(|b| !b.is_ascii_whitespace()).count();
        let keyword = &line[start..start + keyword_len];
        let is_normal = match keyword {
            b"v" => false,
            b"vn" => true,
            _ => {
                out.extend_from_slice(line);
                continue;
            }
        };
        let (v, rest) =
            take_vec3(&line[start + keyword_len..]).with_context(|| format!("OBJ line {}", line_no + 1))?;
        let v = if is_normal {
            DVec3::from_array((rotation * v).to_array().map(|c| snap(c, 1e-9)))
        } else {
            transform.transform_point3(v)
        };
        out.extend_from_slice(keyword);
        for c in v.to_array() {
            out.push(b' ');
            out.extend_from_slice(format_coordinate(c).as_bytes());
        }
        // Optional weight, vertex colour, comment and the original line ending.
        out.extend_from_slice(rest);
    }
    Ok(out)
}

/// Reads three numbers and returns them with the unread remainder.
fn take_vec3(mut text: &[u8]) -> Result<(DVec3, &[u8])> {
    let mut v = [0.0f64; 3];
    for c in &mut v {
        text = text.trim_ascii_start();
        let len = text.iter().take_while(|b| !b.is_ascii_whitespace()).count();
        let token = std::str::from_utf8(&text[..len]).context("invalid number")?;
        *c = token.parse().with_context(|| format!("invalid number '{token}'"))?;
        text = &text[len..];
    }
    Ok((v.into(), text))
}

/// Shortest text for nine significant digits: enough for single-precision readers, and
/// free of floating-point noise such as `0.30000000000000004`.
fn format_coordinate(value: f64) -> String {
    let rounded: f64 = format!("{value:.8e}").parse().unwrap_or(value);
    if rounded.abs() < 1e-12 {
        "0".to_owned()
    } else {
        rounded.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_stl_keeps_header_and_attributes() {
        let mut data = b"solid COLOR=abcd".to_vec();
        data.resize(80, 7);
        data.extend_from_slice(&1u32.to_le_bytes());
        data.extend_from_slice(&[0u8; 12]);
        for v in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
            data.extend_from_slice(&v.to_le_bytes());
        }
        data.extend_from_slice(&[0xAB, 0xCD]);
        let t = DAffine3::from_translation(DVec3::new(0.0, 0.0, 3.0));
        let out = transform_stl(data.clone(), &t).unwrap();
        assert_eq!(out[..84], data[..84]);
        assert_eq!(out[132..], [0xAB, 0xCD]);
        let f = |o: usize| f32::from_le_bytes(out[o..o + 4].try_into().unwrap());
        assert_eq!([f(84), f(88), f(92)], [0.0, 0.0, 1.0]);
        assert_eq!([f(108), f(112), f(116)], [1.0, 0.0, 3.0]);
    }

    #[test]
    fn coordinates_are_short() {
        assert_eq!(format_coordinate(0.1 + 0.2), "0.3");
        assert_eq!(format_coordinate(-1e-17), "0");
        assert_eq!(format_coordinate(123.456), "123.456");
    }
}
