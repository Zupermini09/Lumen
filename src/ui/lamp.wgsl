// The light behind the sign-in page: Lumen's mark as a lamp in a dark room, with dust in its light.

struct Params {
    size: vec2<f32>,
    time: f32,
    // 0 = resting, 1 = searching: the lamp burns brighter.
    level: f32,
}

@group(0) @binding(0) var<uniform> params: Params;

struct Vertex {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> Vertex {
    let corner = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    var out: Vertex;
    out.position = vec4<f32>(corner * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    out.uv = corner;
    return out;
}

fn hash(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn edge(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    let e = b - a;
    let v = p - a;
    let q = v - e * clamp(dot(v, e) / dot(e, e), 0.0, 1.0);
    return vec2<f32>(dot(q, q), v.x * e.y - v.y * e.x);
}

// Distance to the play mark, with round corners.
fn mark(p: vec2<f32>) -> f32 {
    let a = edge(p, vec2<f32>(-0.105, -0.165), vec2<f32>(0.18, 0.0));
    let b = edge(p, vec2<f32>(0.18, 0.0), vec2<f32>(-0.105, 0.165));
    let c = edge(p, vec2<f32>(-0.105, 0.165), vec2<f32>(-0.105, -0.165));
    let far = sqrt(min(a.x, min(b.x, c.x)));
    let inside = max(a.y, max(b.y, c.y)) < 0.0;
    return select(far, -far, inside) - 0.05;
}

fn dust(p: vec2<f32>, cells: f32, drift: vec2<f32>, size: f32) -> f32 {
    let q = p * cells + drift * params.time;
    let cell = floor(q);
    let chance = hash(cell + cells);
    if chance < 0.62 { return 0.0; }
    let place = vec2<f32>(hash(cell + 7.1), hash(cell + 3.7)) * 0.6 + 0.2;
    let twinkle = 0.55 + 0.45 * sin(params.time * (0.4 + chance) + chance * 40.0);
    return smoothstep(size, 0.0, length(q - cell - place)) * twinkle;
}

@fragment
fn fragment(in: Vertex) -> @location(0) vec4<f32> {
    let aspect = params.size.x / params.size.y;
    let place = in.uv * vec2<f32>(aspect, 1.0);
    let p = place - vec2<f32>(aspect - max(0.30, aspect * 0.29), 0.5);
    let breath = 1.0 + 0.04 * sin(params.time * 0.8) + params.level * (0.35 + 0.15 * sin(params.time * 4.0));
    // The mark is drawn at three quarters of the size it is described in.
    let scale = 0.74;
    let d = mark(p / scale) * scale;
    let away = max(d, 0.0);
    let far = length(p);

    // Soft shafts that turn slowly.
    let angle = atan2(p.y, p.x);
    let shafts = 0.55 + 0.10 * sin(angle * 5.0 + params.time * 0.11) + 0.09 * sin(angle * 9.0 - params.time * 0.16) + 0.07 * sin(angle * 14.0 + params.time * 0.07);
    let glow = exp(-away * 13.0) * 0.36 + exp(-away * 4.2) * 0.26 * mix(1.0, shafts * 1.7, smoothstep(0.02, 0.35, away)) + exp(-away * 1.7) * 0.055;

    let ember = vec3<f32>(1.0, 0.50, 0.14);
    let warm = vec3<f32>(1.0, 0.72, 0.36);
    var color = vec3<f32>(12.0, 12.0, 13.0) / 255.0;
    color += mix(ember, warm, exp(-away * 6.0)) * glow * breath;

    let light = exp(-far * 2.6);
    let motes = dust(place, 9.0, vec2<f32>(0.05, 0.09), 0.055) + dust(place, 17.0, vec2<f32>(-0.07, 0.12), 0.07) * 0.6;
    color += warm * motes * light * 1.5 * breath * smoothstep(0.0, 0.05, d);

    // The mark itself, from amber to almost white like the app's icon.
    let across = clamp((p.x / scale + 0.16) / 0.38, 0.0, 1.0);
    var face = mix(vec3<f32>(1.0, 0.60, 0.18), vec3<f32>(1.0, 0.78, 0.42), smoothstep(0.0, 0.6, across));
    face = mix(face, vec3<f32>(1.0, 0.965, 0.89), smoothstep(0.45, 1.0, across));
    let soft = fwidth(d);
    color = mix(color, face, 1.0 - smoothstep(-soft, soft, d));

    // Without a little noise the dark tones show steps.
    color += (hash(in.position.xy) - 0.5) / 160.0;
    return vec4<f32>(clamp(color, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
