struct Uniforms {
    mvp: mat4x4<f32>,
    eye: vec4<f32>,   // camera position (model space)
    light: vec4<f32>, // direction towards the key light (model space)
    up: vec4<f32>,    // world up (model space)
};

@group(0) @binding(0) var<uniform> u: Uniforms;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
};

@vertex
fn vs_flat(@location(0) pos: vec3<f32>) -> VsOut {
    var out: VsOut;
    out.clip = u.mvp * vec4<f32>(pos, 1.0);
    out.pos = pos;
    out.normal = vec3<f32>(0.0);
    return out;
}

@vertex
fn vs_smooth(@location(0) pos: vec3<f32>, @location(1) normal: vec3<f32>) -> VsOut {
    var out: VsOut;
    out.clip = u.mvp * vec4<f32>(pos, 1.0);
    out.pos = pos;
    out.normal = normal;
    return out;
}

@fragment
fn fs_mesh(in: VsOut) -> @location(0) vec4<f32> {
    // Screen-space derivatives give the face normal, so meshes need no normal buffer.
    let face_n = cross(dpdx(in.pos), dpdy(in.pos));
    let to_eye = u.eye.xyz - in.pos;
    let v = normalize(to_eye);

    var n = in.normal;
    if (dot(n, n) < 1e-12) {
        n = face_n;
    }
    if (dot(n, n) < 1e-30) {
        n = to_eye;
    }
    n = normalize(n);
    // Two-sided lighting: winding and normals in real-world files are often inconsistent.
    if (dot(n, v) < 0.0) {
        n = -n;
    }

    let l = normalize(u.light.xyz);
    let diffuse = max(dot(n, l), 0.0);
    let h = normalize(l + v);
    let specular = pow(max(dot(n, h), 0.0), 40.0) * 0.18;
    let sky = dot(n, u.up.xyz) * 0.5 + 0.5;
    let ambient = mix(vec3<f32>(0.06, 0.055, 0.05), vec3<f32>(0.16, 0.17, 0.20), sky);
    let base = vec3<f32>(0.50, 0.53, 0.58);
    let color = base * (ambient + 0.85 * diffuse) + vec3<f32>(specular);
    return vec4<f32>(color, 1.0);
}

@fragment
fn fs_line() -> @location(0) vec4<f32> {
    return vec4<f32>(0.01, 0.012, 0.016, 1.0);
}

struct BgOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) t: f32,
};

// Full-screen triangle with a vertical gradient.
@vertex
fn vs_bg(@builtin(vertex_index) i: u32) -> BgOut {
    let x = f32((i << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(i & 2u) * 2.0 - 1.0;
    var out: BgOut;
    out.clip = vec4<f32>(x, y, 1.0, 1.0);
    out.t = clamp(y * 0.5 + 0.5, 0.0, 1.0);
    return out;
}

@fragment
fn fs_bg(in: BgOut) -> @location(0) vec4<f32> {
    let bottom = vec3<f32>(0.012, 0.013, 0.016);
    let top = vec3<f32>(0.10, 0.115, 0.14);
    return vec4<f32>(mix(bottom, top, in.t), 1.0);
}
