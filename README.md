# view3d

A lightweight, fast-loading 3D viewer for **STL**, **3MF**, **STEP** and **OBJ** files, written in Rust.
Models can also be rotated, laid on a face, scaled and saved.

Made with Claude Opus 5.5.

## Usage

```
view3d [file]              open a model (or drag & drop it onto the window)
view3d --info <files...>   load without a window and print statistics
```

| Input | Action |
|---|---|
| Left drag | Orbit |
| Right / middle drag, Shift + left drag | Pan |
| Mouse wheel | Zoom |
| `O` | Open file dialog |
| `F` | Fit model to window |
| `0` / `1` / `2` / `3` | Iso / front / right / top view |
| `W` | Toggle edge overlay (wireframe) |
| `U` | Toggle Z-up / Y-up (OBJ defaults to Y-up, everything else to Z-up) |
| `L`, then click a face | Lay the model on that face (dragging still orbits) |
| `X` / `Y` / `Z` | Rotate by 90° about that file axis; with Shift the other way |
| `S`, then a number | Scale by a factor (`1.5`) or percentage (`150%`), relative to the current size |
| `Ctrl+Z` | Undo |
| `Ctrl+S` / `Ctrl+Shift+S` | Save / save as |
| `Esc` | Cancel the current input, otherwise quit |

The title bar shows the current dimensions and marks unsaved changes with `*`.

## Saving

| Opened file | Can be saved as |
|---|---|
| STL | STL (binary; header and per-facet attributes are kept, ASCII files become binary) |
| OBJ | OBJ (only `v` and `vn` lines change; materials, texture coordinates and comments stay) or STL |
| STEP, 3MF | STL (triangles only; the original file is never modified) |

- The footprint centre and the height of the underside stay where they were, so a part that stood on
  the build plate still does.
- The original is only replaced once the new file is completely written, and never if another program
  changed it in the meantime.
- STEP and 3MF lengths are converted to millimetres. An OBJ shown Y-up is exported to STL as Z-up.
- An OBJ saved to another folder still refers to its `.mtl` file by the original relative path.

## Why it is fast

- Parsing starts on a worker thread before the window and GPU exist, so both happen in parallel.
- Edits only change a matrix on the GPU; vertices are recomputed when saving.
- On Windows the OpenGL backend is used by default: it initialises in about 0.1 s versus 0.6-0.8 s
  for DX12 or Vulkan. Override with `WGPU_BACKEND=dx12|vulkan|gl`, for example if the window stays white.
- Hand-written STL (parallel binary decoding) and OBJ parsers; 3MF model parts are parsed in parallel.
- Flat shading uses screen-space derivatives, so STL/3MF meshes need no normal buffer
  (12 bytes per vertex, no vertex deduplication).
- Frames are only rendered on input; the viewer idles at 0 % CPU.

## Formats

- **STL**: binary and ASCII (binary files whose header starts with `solid` are detected correctly).
- **3MF**: meshes, components, build transforms and the production extension (`p:path`) used by
  Bambu Studio and PrusaSlicer project files.
- **OBJ**: positions, normals, polygons (fan-triangulated), negative indices. Materials are ignored.
- **STEP**: tessellated with the [truck](https://github.com/ricosjp/truck) CAD kernel; shells are
  meshed in parallel with a tolerance relative to the model size. Limitations: assembly instance
  transforms are not applied, and truck does not support every surface type that commercial kernels do.
  Build without STEP for a smaller binary: `cargo build --release --no-default-features`.

## Build

```
cargo build --release
```

## Windows installer

```
powershell -ExecutionPolicy Bypass -File installer\build.ps1
```

Requires [Inno Setup 6](https://jrsoftware.org/isinfo.php) (`winget install JRSoftware.InnoSetup`) and
writes `target\installer\view3d-setup-<version>.exe`.

- Installs per user without administrator rights; the first page offers an all-users installation.
- The "Additional tasks" page offers to make view3d the default program for STL, 3MF and STEP
  (checked) and OBJ (unchecked, since `.obj` is also used for compiler object files).
- view3d is always added to the "Open with" menu and to Settings > Default apps.
- If you once picked another program with "Open with > Always", Windows keeps that choice and
  installers cannot override it. Setup then offers to open the Default apps settings for view3d.
- Uninstalling restores the previous default program for each file type.
- Silent install: `view3d-setup-<version>.exe /VERYSILENT /TASKS="assoc,assoc\stl,assoc\3mf,assoc\step"`.

`assets/make_icon.py` regenerates the application icon (requires Pillow).
