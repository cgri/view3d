//! The open file: its mesh, the pending edit, undo history and saving.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{bail, Context, Result};
use glam::{DAffine3, DMat3, DVec3};

use crate::edit::{placement, Bounds, Edit};
use crate::loaders::{Format, LoadedModel};
use crate::mesh::Mesh;
use crate::writers;

/// Identifies a file version, to notice changes made by other programs.
#[derive(Clone, Copy, PartialEq)]
pub struct Stamp {
    modified: Option<SystemTime>,
    len: u64,
}

impl Stamp {
    pub fn of(path: &Path) -> Result<Self> {
        let meta = fs::metadata(path).with_context(|| format!("cannot read {}", path.display()))?;
        Ok(Self {
            modified: meta.modified().ok(),
            len: meta.len(),
        })
    }
}

pub struct Document {
    pub path: PathBuf,
    pub mesh: Mesh,
    pub format: Format,
    /// Bounding box in file coordinates, as loaded.
    original: Bounds,
    edit: Edit,
    /// Box of the edited mesh relative to the original centre.
    edited: Bounds,
    undo: Vec<Edit>,
    /// Edit last written anywhere, including exports.
    saved: Edit,
    /// Edit and placement already contained in the file at `path`. Saving applies only the
    /// difference, so saving twice does not transform the file twice.
    on_disk: (Edit, DAffine3),
    stamp: Stamp,
}

impl Document {
    pub fn new(path: PathBuf, model: LoadedModel) -> Self {
        Self {
            path,
            edited: model.mesh.bounds_under(&DMat3::IDENTITY),
            mesh: model.mesh,
            format: model.format,
            original: model.bounds,
            edit: Edit::IDENTITY,
            undo: Vec::new(),
            saved: Edit::IDENTITY,
            on_disk: (Edit::IDENTITY, DAffine3::IDENTITY),
            stamp: model.stamp,
        }
    }

    pub fn edit(&self) -> Edit {
        self.edit
    }

    pub fn is_dirty(&self) -> bool {
        self.edit != self.saved
    }

    pub fn size(&self) -> DVec3 {
        self.edited.size()
    }

    pub fn radius(&self) -> f32 {
        (self.size().length() * 0.5).max(1e-6) as f32
    }

    /// Transform for display: the edited model, centred on the origin.
    pub fn view_transform(&self) -> DAffine3 {
        DAffine3::from_mat3_translation(self.edit.matrix(), -self.edited.center())
    }

    pub fn apply(&mut self, edit: Edit) {
        if edit != self.edit {
            self.undo.push(self.edit);
            self.set_edit(edit);
        }
    }

    /// Returns whether there was anything to undo.
    pub fn undo(&mut self) -> bool {
        let Some(edit) = self.undo.pop() else {
            return false;
        };
        self.set_edit(edit);
        true
    }

    fn set_edit(&mut self, edit: Edit) {
        self.edit = edit;
        self.edited = self.mesh.bounds_under(&edit.matrix());
    }

    /// Whether the edit can be written back into the original file.
    pub fn can_save_in_place(&self) -> bool {
        matches!(self.format, Format::Stl | Format::Obj)
    }

    pub fn matches_disk(&self) -> bool {
        self.edit == self.on_disk.0
    }

    /// File types offered by "Save as"; the first is the default.
    pub fn save_formats(&self) -> &'static [&'static str] {
        match self.format {
            Format::Obj => &["obj", "stl"],
            _ => &["stl"],
        }
    }

    /// Writes the edited model. Saving in the source format transforms the original file and
    /// continues with the new one; any other combination exports the triangles as STL.
    /// `y_up` tells which file axis is currently shown as vertical.
    pub fn save(&mut self, target: &Path, y_up: bool) -> Result<()> {
        let up = if y_up { 1 } else { 2 };
        let transform = placement(&self.edit, self.original, self.edited, up);
        let ext = target
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let target_format = match ext.as_str() {
            "stl" => Format::Stl,
            "obj" => Format::Obj,
            _ => bail!("cannot save as '.{ext}', choose .{}", self.save_formats().join(" or .")),
        };

        if target_format == self.format {
            if Stamp::of(&self.path)? != self.stamp {
                bail!("{} was changed by another program; reopen it first", self.path.display());
            }
            let data = fs::read(&self.path).with_context(|| format!("cannot read {}", self.path.display()))?;
            let output = if self.matches_disk() {
                data
            } else {
                let delta = transform * self.on_disk.1.inverse();
                match target_format {
                    Format::Stl => writers::transform_stl(data, &delta)?,
                    _ => writers::transform_obj(&data, &delta)?,
                }
            };
            replace_file(target, &output)?;
            if !self.matches_disk() {
                self.on_disk = (self.edit, transform);
            }
            self.path = target.to_owned();
            self.stamp = Stamp::of(target)?;
        } else if target_format == Format::Stl {
            // STL is Z-up by convention, so keep upright what is shown upright.
            let upright = if y_up {
                DAffine3::from_mat3(DMat3::from_cols(DVec3::X, DVec3::Z, DVec3::NEG_Y))
            } else {
                DAffine3::IDENTITY
            };
            let from_mesh = upright * transform * DAffine3::from_translation(self.original.center());
            replace_file(target, &writers::mesh_to_stl(&self.mesh, &from_mesh)?)?;
        } else {
            bail!("this model can only be saved as .{}", self.save_formats().join(" or ."));
        }
        self.saved = self.edit;
        Ok(())
    }
}

/// Writes next to the target first, so a failure never leaves a damaged file behind.
fn replace_file(target: &Path, data: &[u8]) -> Result<()> {
    // Follow symbolic links instead of replacing them.
    let target = fs::canonicalize(target).unwrap_or_else(|_| target.to_owned());
    let mut name = target.file_name().context("invalid file name")?.to_owned();
    name.push(format!(".{}.tmp", std::process::id()));
    let temp = target.with_file_name(name);

    let write = || -> std::io::Result<()> {
        let mut file = fs::File::create(&temp)?;
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, &target)
    };
    write().map_err(|e| {
        let _ = fs::remove_file(&temp);
        anyhow::Error::new(e).context(format!("cannot write {}", target.display()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loaders;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("view3d-test-{}-{name}", std::process::id()));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn open(path: &Path) -> Document {
        Document::new(path.to_owned(), loaders::load(path).unwrap())
    }

    fn assert_box(doc: &Document, min: [f64; 3], max: [f64; 3]) {
        let b = doc.original;
        assert!((b.min - DVec3::from(min)).length() < 1e-4, "{b:?}");
        assert!((b.max - DVec3::from(max)).length() < 1e-4, "{b:?}");
    }

    // A tetrahedron with box (10,20,5)..(12,24,11), away from the origin.
    const OBJ: &str = "# keep me\r\nmtllib a.mtl\r\nv 10 20 5 1 0 0\r\nv 12 20 5\r\nv 10 24 5\r\nv 10 20 11\r\n\
        vt 0.5 0.5\r\nvn 0 0 -1\r\nusemtl red\r\nf 1/1/1 3/1/1 2/1/1\r\nf 1/1/1 2/1/1 4/1/1\r\n\
        f 1/1/1 4/1/1 3/1/1\r\nf 2/1/1 3/1/1 4/1/1\r\n";

    fn binary_stl(dir: &TempDir) -> PathBuf {
        let obj = dir.0.join("source.obj");
        fs::write(&obj, OBJ).unwrap();
        let stl = dir.0.join("part.stl");
        open(&obj).save(&stl, false).unwrap();
        stl
    }

    #[test]
    fn stl_keeps_height_and_repeated_saves_do_not_accumulate() {
        let dir = TempDir::new("stl");
        let path = binary_stl(&dir);
        let mut doc = open(&path);
        assert_box(&doc, [10.0, 20.0, 5.0], [12.0, 24.0, 11.0]);

        doc.apply(doc.edit().rotated(DVec3::X, 90.0).scaled(2.0));
        assert!(doc.is_dirty());
        doc.save(&path, false).unwrap();
        assert!(!doc.is_dirty());
        // Size 2x4x6 becomes 4x12x8, centred on (11, 22) and still starting at z = 5.
        assert_box(&open(&path), [9.0, 16.0, 5.0], [13.0, 28.0, 13.0]);

        doc.apply(doc.edit().scaled(0.5));
        doc.save(&path, false).unwrap();
        assert_box(&open(&path), [10.0, 19.0, 5.0], [12.0, 25.0, 9.0]);

        while doc.undo() {}
        assert!(doc.is_dirty());
        doc.save(&path, false).unwrap();
        assert_box(&open(&path), [10.0, 20.0, 5.0], [12.0, 24.0, 11.0]);
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 2, "temporary file left behind");
    }

    #[test]
    fn obj_keeps_everything_but_coordinates() {
        let dir = TempDir::new("obj");
        let path = dir.0.join("part.obj");
        fs::write(&path, OBJ).unwrap();
        let mut doc = open(&path);
        doc.apply(doc.edit().rotated(DVec3::Z, 90.0));
        let copy = dir.0.join("copy.obj");
        doc.save(&copy, true).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), OBJ);
        assert_eq!(doc.path, copy);

        let text = fs::read_to_string(&copy).unwrap();
        assert!(text.starts_with("# keep me\r\nmtllib a.mtl\r\nv 13 20 5 1 0 0\r\n"), "{text}");
        assert!(text.contains("vt 0.5 0.5\r\nvn 0 0 -1\r\nusemtl red\r\nf 1/1/1 3/1/1 2/1/1\r\n"), "{text}");
        // Y-up: the underside (minimum y) stays at 20.
        assert_box(&open(&copy), [9.0, 20.0, 5.0], [13.0, 22.0, 11.0]);
    }

    #[test]
    fn y_up_export_to_stl_stands_upright() {
        let dir = TempDir::new("export");
        let path = dir.0.join("part.obj");
        fs::write(&path, OBJ).unwrap();
        let stl = dir.0.join("part.stl");
        let mut doc = open(&path);
        doc.save(&stl, true).unwrap();
        assert_eq!(doc.path, path);
        // (x, y, z) becomes (x, -z, y).
        assert_box(&open(&stl), [10.0, -11.0, 20.0], [12.0, -5.0, 24.0]);
    }

    #[test]
    fn refuses_to_overwrite_external_changes() {
        let dir = TempDir::new("changed");
        let path = binary_stl(&dir);
        let mut doc = open(&path);
        doc.apply(doc.edit().scaled(2.0));
        fs::write(&path, b"something else").unwrap();
        assert!(doc.save(&path, false).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"something else");
        assert!(doc.is_dirty());
    }
}
