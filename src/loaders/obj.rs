use std::collections::HashMap;

use anyhow::{bail, Context, Result};

use crate::mesh::Mesh;

const NO_NORMAL: u32 = u32::MAX;

pub fn load(data: &[u8]) -> Result<Mesh> {
    let mut v: Vec<[f32; 3]> = Vec::new();
    let mut vn: Vec<[f32; 3]> = Vec::new();
    // Triangle corners as (position index, normal index or NO_NORMAL).
    let mut corners: Vec<(u32, u32)> = Vec::new();
    let mut polygon: Vec<(u32, u32)> = Vec::new();

    for (line_no, line) in data.split(|&b| b == b'\n').enumerate() {
        let mut tokens = line
            .split(|b| b.is_ascii_whitespace())
            .filter(|t| !t.is_empty());
        let result = match tokens.next() {
            Some(b"v") => parse_vec3(&mut tokens).map(|p| v.push(p)),
            Some(b"vn") => parse_vec3(&mut tokens).map(|n| vn.push(n)),
            Some(b"f") => {
                polygon.clear();
                let mut ok = Ok(());
                for token in tokens {
                    match parse_corner(token, v.len(), vn.len()) {
                        Ok(c) => polygon.push(c),
                        Err(e) => {
                            ok = Err(e);
                            break;
                        }
                    }
                }
                // Fan triangulation handles the convex polygons OBJ exporters write.
                for i in 1..polygon.len().saturating_sub(1) {
                    corners.extend_from_slice(&[polygon[0], polygon[i], polygon[i + 1]]);
                }
                ok
            }
            _ => Ok(()),
        };
        result.with_context(|| format!("OBJ line {}", line_no + 1))?;
    }

    if corners.iter().any(|&(p, n)| p as usize >= v.len() || (n != NO_NORMAL && n as usize >= vn.len())) {
        bail!("face references a vertex that does not exist");
    }

    let has_normals = !vn.is_empty() && corners.iter().all(|&(_, n)| n != NO_NORMAL);
    if !has_normals {
        return Ok(Mesh {
            positions: v,
            normals: None,
            indices: Some(corners.into_iter().map(|(p, _)| p).collect()),
        });
    }

    // The GPU needs one index per (position, normal) pair.
    let mut remap: HashMap<(u32, u32), u32> = HashMap::with_capacity(v.len());
    let mut positions = Vec::with_capacity(v.len());
    let mut normals = Vec::with_capacity(v.len());
    let indices = corners
        .into_iter()
        .map(|key| {
            *remap.entry(key).or_insert_with(|| {
                positions.push(v[key.0 as usize]);
                normals.push(vn[key.1 as usize]);
                (positions.len() - 1) as u32
            })
        })
        .collect();
    Ok(Mesh {
        positions,
        normals: Some(normals),
        indices: Some(indices),
    })
}

fn parse_vec3<'a>(tokens: &mut impl Iterator<Item = &'a [u8]>) -> Result<[f32; 3]> {
    let mut out = [0.0f32; 3];
    for c in &mut out {
        *c = super::parse_f32(tokens.next().context("expected three coordinates")?)?;
    }
    Ok(out)
}

/// Parses `v`, `v/vt`, `v//vn` or `v/vt/vn`; indices are 1-based or negative (relative).
fn parse_corner(token: &[u8], v_len: usize, vn_len: usize) -> Result<(u32, u32)> {
    let mut parts = token.split(|&b| b == b'/');
    let p = resolve(parts.next().unwrap_or_default(), v_len)?;
    let _texcoord = parts.next();
    let n = match parts.next() {
        Some(s) if !s.is_empty() => resolve(s, vn_len)?,
        _ => NO_NORMAL,
    };
    Ok((p, n))
}

fn resolve(token: &[u8], len: usize) -> Result<u32> {
    let s = std::str::from_utf8(token).context("invalid index")?;
    let i: i64 = s.parse().with_context(|| format!("invalid index '{s}'"))?;
    let index = match i {
        i if i > 0 => i - 1,
        i if i < 0 => len as i64 + i,
        _ => bail!("index 0 is not valid in OBJ"),
    };
    u32::try_from(index).with_context(|| format!("index {i} out of range"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quad_without_normals() {
        let mesh = load(b"v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3 4\n").unwrap();
        assert_eq!(mesh.triangle_count(), 2);
        assert!(mesh.normals.is_none());
        assert_eq!(mesh.indices.unwrap(), vec![0, 1, 2, 0, 2, 3]);
    }

    #[test]
    fn normals_and_negative_indices() {
        let src = b"v 0 0 0\nv 1 0 0\nv 0 1 0\nvn 0 0 1\nf -3//1 -2//1 -1//1\n";
        let mesh = load(src).unwrap();
        assert_eq!(mesh.positions.len(), 3);
        assert_eq!(mesh.normals.unwrap()[0], [0.0, 0.0, 1.0]);
    }
}
