use anyhow::{bail, Context, Result};
use rayon::prelude::*;

use crate::mesh::Mesh;

pub const HEADER: usize = 84;
pub const RECORD: usize = 50;

pub fn load(data: &[u8]) -> Result<Mesh> {
    if let Some(count) = binary_count(data) {
        return Ok(binary(&data[HEADER..], count));
    }
    if is_ascii_stl(data) {
        return ascii(data);
    }
    bail!("not a valid STL file")
}

/// Number of facets if `data` is a binary STL file.
pub fn binary_count(data: &[u8]) -> Option<usize> {
    if data.len() < HEADER {
        return None;
    }
    // An exact size match is the reliable test: some binary files start with "solid" too.
    let count = u32::from_le_bytes(data[80..84].try_into().unwrap()) as usize;
    if count.checked_mul(RECORD).and_then(|n| n.checked_add(HEADER)) == Some(data.len()) {
        return Some(count);
    }
    // Binary file with a wrong triangle count or trailing bytes: use what is there.
    (data.len() >= HEADER + RECORD && !is_ascii_stl(data)).then(|| (data.len() - HEADER) / RECORD)
}

fn is_ascii_stl(data: &[u8]) -> bool {
    let start = data.iter().position(|b| !b.is_ascii_whitespace()).unwrap_or(data.len());
    let head = &data[start..data.len().min(start + 1024)];
    head.starts_with(b"solid") && head.windows(5).any(|w| w == b"facet")
}

fn binary(body: &[u8], count: usize) -> Mesh {
    let mut positions = vec![[0.0f32; 3]; count * 3];
    positions
        .par_chunks_mut(3)
        .zip(body.par_chunks_exact(RECORD))
        .for_each(|(out, record)| {
            out.copy_from_slice(&read_corners(record));
        });
    Mesh {
        positions,
        normals: None,
        indices: None,
    }
}

/// Reads the corners of a facet record. The 12-byte normal in front is skipped: it is often
/// wrong, and flat shading derives its own.
#[inline]
pub fn read_corners(record: &[u8]) -> [[f32; 3]; 3] {
    [12, 24, 36].map(|o| [read_f32(record, o), read_f32(record, o + 4), read_f32(record, o + 8)])
}

#[inline]
fn read_f32(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn ascii(data: &[u8]) -> Result<Mesh> {
    let mut positions = Vec::with_capacity(data.len() / 80);
    let mut tokens = data
        .split(|b| b.is_ascii_whitespace())
        .filter(|t| !t.is_empty());
    while let Some(token) = tokens.next() {
        if token == b"vertex" {
            let mut p = [0.0f32; 3];
            for c in &mut p {
                *c = super::parse_f32(tokens.next().context("truncated vertex")?)?;
            }
            positions.push(p);
        }
    }
    if positions.len() % 3 != 0 {
        bail!("facet with a vertex count other than 3");
    }
    Ok(Mesh {
        positions,
        normals: None,
        indices: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ascii() {
        let src = b"solid t\n facet normal 0 0 1\n outer loop\n vertex 0 0 0\n vertex 1 0 0\n vertex 0 1 0\n endloop\n endfacet\nendsolid t\n";
        let mesh = load(src).unwrap();
        assert_eq!(mesh.triangle_count(), 1);
        assert_eq!(mesh.positions[1], [1.0, 0.0, 0.0]);
    }

    #[test]
    fn parses_binary_starting_with_solid() {
        let mut data = b"solid but actually binary".to_vec();
        data.resize(80, 0);
        data.extend_from_slice(&1u32.to_le_bytes());
        data.extend_from_slice(&[0u8; 12]);
        for v in [0.0f32, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 3.0, 0.0] {
            data.extend_from_slice(&v.to_le_bytes());
        }
        data.extend_from_slice(&[0u8; 2]);
        let mesh = load(&data).unwrap();
        assert_eq!(mesh.triangle_count(), 1);
        assert_eq!(mesh.positions[2], [0.0, 3.0, 0.0]);
    }
}
