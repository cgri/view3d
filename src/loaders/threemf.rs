//! 3MF: a ZIP archive with XML model parts. Supports components, build transforms and the
//! production extension (`p:path`), which slicers such as Bambu Studio and PrusaSlicer use
//! to keep each object in its own part.

use std::collections::HashMap;
use std::io::{Cursor, Read};

use anyhow::{bail, Context, Result};
use glam::{Affine3A, Vec3, Vec3A};
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use rayon::prelude::*;
use zip::ZipArchive;

use super::parse_f32;
use crate::mesh::Mesh;

const DEFAULT_ROOT: &str = "3d/3dmodel.model";
const MAX_DEPTH: usize = 32;

#[derive(Default)]
struct Object {
    positions: Vec<[f32; 3]>,
    triangles: Vec<[u32; 3]>,
    components: Vec<Reference>,
}

/// A component inside an object, or an item of the build.
struct Reference {
    object_id: u32,
    /// Model part holding the object (production extension); `None` means the same part.
    path: Option<String>,
    transform: Affine3A,
}

#[derive(Default)]
struct ModelPart {
    objects: HashMap<u32, Object>,
    build: Vec<Reference>,
    /// Millimetres per length unit; `None` for the default of one.
    unit: Option<f32>,
}

pub fn load(data: &[u8]) -> Result<Mesh> {
    let mut archive = ZipArchive::new(Cursor::new(data)).context("not a valid 3MF (ZIP) file")?;
    let root = root_part(&mut archive).unwrap_or_else(|| DEFAULT_ROOT.to_owned());

    // Read every model part, then parse them in parallel.
    let mut raw = Vec::new();
    for i in 0..archive.len() {
        let mut file = archive.by_index(i)?;
        if file.is_file() && file.name().to_ascii_lowercase().ends_with(".model") {
            let mut bytes = Vec::with_capacity(file.size() as usize);
            file.read_to_end(&mut bytes)?;
            raw.push((normalize(file.name()), bytes));
        }
    }
    let parts: HashMap<String, ModelPart> = raw
        .into_par_iter()
        .map(|(name, bytes)| {
            let part = parse_part(&bytes).with_context(|| format!("in {name}"))?;
            Ok((name, part))
        })
        .collect::<Result<_>>()?;

    let root_part = parts.get(&root).context("3MF has no root model part")?;
    let unit = Affine3A::from_scale(Vec3::splat(root_part.unit.unwrap_or(1.0)));
    let mut out = Builder::default();
    for item in &root_part.build {
        let path = item.path.as_deref().map(normalize).unwrap_or_else(|| root.clone());
        out.emit(&parts, &path, item.object_id, unit * item.transform, 0)?;
    }
    Ok(Mesh {
        positions: out.positions,
        normals: None,
        indices: Some(out.indices),
    })
}

#[derive(Default)]
struct Builder {
    positions: Vec<[f32; 3]>,
    indices: Vec<u32>,
}

impl Builder {
    fn emit(
        &mut self,
        parts: &HashMap<String, ModelPart>,
        path: &str,
        object_id: u32,
        transform: Affine3A,
        depth: usize,
    ) -> Result<()> {
        if depth > MAX_DEPTH {
            bail!("component nesting too deep (cyclic reference?)");
        }
        let object = parts
            .get(path)
            .and_then(|p| p.objects.get(&object_id))
            .with_context(|| format!("object {object_id} not found in {path}"))?;

        if !object.triangles.is_empty() {
            let base = self.positions.len() as u32;
            let count = object.positions.len() as u32;
            self.positions.extend(
                object
                    .positions
                    .iter()
                    .map(|p| transform.transform_point3(Vec3::from(*p)).to_array()),
            );
            for t in &object.triangles {
                if t.iter().any(|&i| i >= count) {
                    bail!("triangle references a missing vertex in object {object_id}");
                }
                self.indices.extend(t.iter().map(|&i| base + i));
            }
        }
        for c in &object.components {
            let child_path = c.path.as_deref().map(normalize);
            let child_path = child_path.as_deref().unwrap_or(path);
            self.emit(parts, child_path, c.object_id, transform * c.transform, depth + 1)?;
        }
        Ok(())
    }
}

fn normalize(path: &str) -> String {
    path.trim_start_matches(['/', '\\']).replace('\\', "/").to_ascii_lowercase()
}

/// Finds the start part declared in `_rels/.rels`.
fn root_part(archive: &mut ZipArchive<Cursor<&[u8]>>) -> Option<String> {
    let mut xml = Vec::new();
    archive.by_name("_rels/.rels").ok()?.read_to_end(&mut xml).ok()?;
    let mut reader = Reader::from_reader(xml.as_slice());
    loop {
        match reader.read_event().ok()? {
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == b"Relationship" => {
                let mut target = None;
                let mut is_model = false;
                for a in e.attributes().flatten() {
                    match a.key.local_name().as_ref() {
                        b"Target" => target = Some(String::from_utf8_lossy(&a.value).into_owned()),
                        b"Type" => is_model = a.value.ends_with(b"/3dmodel"),
                        _ => {}
                    }
                }
                if is_model {
                    return target.map(|t| normalize(&t));
                }
            }
            Event::Eof => return None,
            _ => {}
        }
    }
}

fn parse_part(xml: &[u8]) -> Result<ModelPart> {
    let mut reader = Reader::from_reader(xml);
    let mut part = ModelPart::default();
    let mut current: Option<(u32, Object)> = None;

    loop {
        match reader.read_event()? {
            Event::Start(e) | Event::Empty(e) => match e.local_name().as_ref() {
                b"vertex" => {
                    if let Some((_, obj)) = &mut current {
                        obj.positions.push(parse_vertex(&e)?);
                    }
                }
                b"triangle" => {
                    if let Some((_, obj)) = &mut current {
                        obj.triangles.push(parse_triangle(&e)?);
                    }
                }
                b"model" => {
                    part.unit = attr(&e, b"unit")?.map(|unit| match unit.as_slice() {
                        b"micron" => 0.001,
                        b"centimeter" => 10.0,
                        b"inch" => 25.4,
                        b"foot" => 304.8,
                        b"meter" => 1000.0,
                        _ => 1.0,
                    });
                }
                b"object" => {
                    let id = attr(&e, b"id")?.context("object without id")?;
                    current = Some((parse_u32(&id)?, Object::default()));
                }
                b"component" => {
                    let reference = parse_reference(&e)?;
                    if let Some((_, obj)) = &mut current {
                        obj.components.push(reference);
                    }
                }
                b"item" => part.build.push(parse_reference(&e)?),
                _ => {}
            },
            Event::End(e) if e.local_name().as_ref() == b"object" => {
                if let Some((id, obj)) = current.take() {
                    part.objects.insert(id, obj);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(part)
}

fn parse_vertex(e: &BytesStart) -> Result<[f32; 3]> {
    let mut p = [0.0f32; 3];
    for a in e.attributes().with_checks(false) {
        let a = a?;
        match a.key.local_name().as_ref() {
            b"x" => p[0] = parse_f32(&a.value)?,
            b"y" => p[1] = parse_f32(&a.value)?,
            b"z" => p[2] = parse_f32(&a.value)?,
            _ => {}
        }
    }
    Ok(p)
}

fn parse_triangle(e: &BytesStart) -> Result<[u32; 3]> {
    let mut t = [0u32; 3];
    for a in e.attributes().with_checks(false) {
        let a = a?;
        match a.key.local_name().as_ref() {
            b"v1" => t[0] = parse_u32(&a.value)?,
            b"v2" => t[1] = parse_u32(&a.value)?,
            b"v3" => t[2] = parse_u32(&a.value)?,
            _ => {}
        }
    }
    Ok(t)
}

fn parse_reference(e: &BytesStart) -> Result<Reference> {
    let mut object_id = None;
    let mut path = None;
    let mut transform = Affine3A::IDENTITY;
    for a in e.attributes().with_checks(false) {
        let a = a?;
        match a.key.local_name().as_ref() {
            b"objectid" => object_id = Some(parse_u32(&a.value)?),
            b"path" => path = Some(String::from_utf8_lossy(&a.value).into_owned()),
            b"transform" => transform = parse_transform(&a.value)?,
            _ => {}
        }
    }
    Ok(Reference {
        object_id: object_id.context("reference without objectid")?,
        path,
        transform,
    })
}

/// 3MF matrices are 4x3, row-vector convention: `p' = [x y z 1] * M`.
fn parse_transform(bytes: &[u8]) -> Result<Affine3A> {
    let values = bytes
        .split(|b| b.is_ascii_whitespace())
        .filter(|t| !t.is_empty())
        .map(parse_f32)
        .collect::<Result<Vec<_>>>()?;
    let m: [f32; 12] = values
        .try_into()
        .map_err(|_| anyhow::anyhow!("transform must have 12 values"))?;
    Ok(Affine3A::from_cols(
        Vec3A::new(m[0], m[1], m[2]),
        Vec3A::new(m[3], m[4], m[5]),
        Vec3A::new(m[6], m[7], m[8]),
        Vec3A::new(m[9], m[10], m[11]),
    ))
}

fn attr(e: &BytesStart, name: &[u8]) -> Result<Option<Vec<u8>>> {
    for a in e.attributes().with_checks(false) {
        let a = a?;
        if a.key.local_name().as_ref() == name {
            return Ok(Some(a.value.into_owned()));
        }
    }
    Ok(None)
}

fn parse_u32(bytes: &[u8]) -> Result<u32> {
    let s = std::str::from_utf8(bytes).context("invalid index")?.trim();
    s.parse().with_context(|| format!("invalid index '{s}'"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn archive(files: &[(&str, &str)]) -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(&mut buf);
        for (name, content) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(content.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        buf.into_inner()
    }

    const TRIANGLE: &str = r#"<object id="1" type="model"><mesh>
        <vertices><vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/></vertices>
        <triangles><triangle v1="0" v2="1" v3="2"/></triangles></mesh></object>"#;

    #[test]
    fn build_items_with_transforms() {
        let model = format!(
            r#"<?xml version="1.0"?><model unit="millimeter" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
            <resources>{TRIANGLE}</resources>
            <build><item objectid="1"/><item objectid="1" transform="1 0 0 0 1 0 0 0 1 10 0 5"/></build></model>"#
        );
        let mesh = load(&archive(&[("3D/3dmodel.model", &model)])).unwrap();
        assert_eq!(mesh.triangle_count(), 2);
        assert_eq!(mesh.positions[4], [11.0, 0.0, 5.0]);
    }

    #[test]
    fn production_extension_paths() {
        let rels = r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
            <Relationship Target="/3D/main.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>"#;
        let main = r#"<model xmlns:p="http://schemas.microsoft.com/3dmanufacturing/production/2015/06"><resources>
            <object id="5"><components><component p:path="/3D/Objects/object_1.model" objectid="1" transform="2 0 0 0 2 0 0 0 2 0 0 0"/></components></object>
            </resources><build><item objectid="5"/></build></model>"#;
        let obj = format!("<model><resources>{TRIANGLE}</resources></model>");
        let mesh = load(&archive(&[
            ("_rels/.rels", rels),
            ("3D/main.model", main),
            ("3D/Objects/object_1.model", &obj),
        ]))
        .unwrap();
        assert_eq!(mesh.triangle_count(), 1);
        assert_eq!(mesh.positions[1], [2.0, 0.0, 0.0]);
    }
}
