// Draws a video picture: YUV (8 or 10 bit) or RGB in, screen colours out, with tone mapping for HDR.

struct Params {
    // x: 0 = RGB, 1 = YUV 8 bit, 2 = YUV 10 bit; y: 0 = SDR, 1 = PQ, 2 = HLG; z: 1 = BT.2020 colours, 2 = BT.601; w: 1 = shrinking
    mode: vec4<u32>,
    // The part of the textures in use (rows are padded), and the size of one source pixel.
    used: vec2<f32>,
    pixel: vec2<f32>,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var linear_sampler: sampler;
@group(0) @binding(2) var plane0: texture_2d<f32>;
@group(0) @binding(3) var plane1: texture_2d<f32>;
@group(0) @binding(4) var plane2: texture_2d<f32>;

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

// 10-bit samples are uploaded as two bytes. Graphics cards blend bytes with byte precision, which would ruin the upper
// one, so those are read exactly and blended here.
fn level(plane: texture_2d<f32>, uv: vec2<f32>) -> f32 {
    if params.mode.x != 2u {
        return textureSampleLevel(plane, linear_sampler, uv, 0.0).r;
    }
    let low = textureGather(0, plane, linear_sampler, uv);
    let high = textureGather(1, plane, linear_sampler, uv);
    let samples = (low * 255.0 + high * 65280.0) / 1023.0;
    // The small addition keeps this on the same side as the hardware's rounding.
    let at = fract(uv * vec2<f32>(textureDimensions(plane)) - 0.5 + 1.0 / 512.0);
    return mix(mix(samples.w, samples.z, at.x), mix(samples.x, samples.y, at.x), at.y);
}

fn fetch(uv: vec2<f32>) -> vec3<f32> {
    let limited = clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0) - params.pixel * 0.5);
    if params.mode.x == 0u {
        return textureSampleLevel(plane0, linear_sampler, limited * params.used, 0.0).rgb;
    }
    // Stay half a chroma pixel (one luma pixel) inside, or the padding bleeds in at the edges.
    // Its rows have padding of their own, so the part in use is worked out from the picture's size.
    let chroma_used = 0.5 / (params.pixel * vec2<f32>(textureDimensions(plane1)));
    let chroma = clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0) - params.pixel) * chroma_used;
    let y = level(plane0, limited * params.used);
    let u = level(plane1, chroma);
    let v = level(plane2, chroma);
    // Limited range: 16-235 / 16-240 of 255 (the same fractions, times four, in 10 bit).
    var peak = 255.0;
    if params.mode.x == 2u { peak = 255.75; }
    let luma = (y * peak - 16.0) / 219.0;
    let cb = (u * peak - 128.0) / 224.0;
    let cr = (v * peak - 128.0) / 224.0;
    if params.mode.z == 1u {
        return vec3<f32>(luma + 1.4746 * cr, luma - 0.16455 * cb - 0.57135 * cr, luma + 1.8814 * cb);
    }
    if params.mode.z == 2u {
        return vec3<f32>(luma + 1.402 * cr, luma - 0.344136 * cb - 0.714136 * cr, luma + 1.772 * cb);
    }
    return vec3<f32>(luma + 1.5748 * cr, luma - 0.187324 * cb - 0.468124 * cr, luma + 1.8556 * cb);
}

// SMPTE ST 2084: signal to light, in units of 100 nits.
fn pq_to_light(signal: vec3<f32>) -> vec3<f32> {
    let p = pow(clamp(signal, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.0 / 78.84375));
    let top = max(p - 0.8359375, vec3<f32>(0.0));
    return pow(top / (18.8515625 - 18.6875 * p), vec3<f32>(1.0 / 0.1593017578125)) * 100.0;
}

// ARIB STD-B67 with the system gamma of a 1000 nit screen, in units of 100 nits.
fn hlg_to_light(signal: vec3<f32>) -> vec3<f32> {
    let s = clamp(signal, vec3<f32>(0.0), vec3<f32>(1.0));
    let low = s * s / 3.0;
    let high = (exp((s - 0.55991073) / 0.17883277) + 0.28466892) / 12.0;
    let scene = select(high, low, s <= vec3<f32>(0.5));
    let y = max(dot(scene, vec3<f32>(0.2627, 0.678, 0.0593)), 1e-6);
    return scene * pow(y, 0.2) * 10.0;
}

// Leaves everything up to 60% of SDR white (203 nits) as it is and rolls the rest off so that 1000 nits just fits.
// Works on the brightest channel, which keeps the hue.
fn tone_map(light: vec3<f32>) -> vec3<f32> {
    let x = light / 2.03;
    let peak = max(max(x.r, x.g), max(x.b, 1e-6));
    let knee = 0.6;
    if peak <= knee {
        return x;
    }
    let limit = (10.0 / 2.03 - knee) / (1.0 - knee);
    let over = (peak - knee) / (1.0 - knee);
    let mapped = knee + (1.0 - knee) * over * (1.0 + over / (limit * limit)) / (1.0 + over);
    return x * (min(mapped, 1.0) / peak);
}

fn bt2020_to_bt709(c: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        1.660491 * c.r - 0.587641 * c.g - 0.07285 * c.b,
        -0.12455 * c.r + 1.1329 * c.g - 0.008349 * c.b,
        -0.018151 * c.r - 0.100579 * c.g + 1.11873 * c.b,
    );
}

// Signal to what the screen gets.
fn shown(signal: vec3<f32>) -> vec3<f32> {
    var color = signal;
    if params.mode.y != 0u {
        var light: vec3<f32>;
        if params.mode.y == 1u { light = pq_to_light(color); } else { light = hlg_to_light(color); }
        color = clamp(bt2020_to_bt709(tone_map(light)), vec3<f32>(0.0), vec3<f32>(1.0));
        color = pow(color, vec3<f32>(1.0 / 2.2));
    }
    return clamp(color, vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fragment(in: Vertex) -> @location(0) vec4<f32> {
    var color: vec3<f32>;
    if params.mode.w == 1u {
        // Shown smaller than it is: average four samples so fine detail does not shimmer.
        let d = vec2<f32>(dpdx(in.uv.x), dpdy(in.uv.y)) * 0.25;
        color = (fetch(in.uv + d) + fetch(in.uv - d) + fetch(in.uv + vec2<f32>(d.x, -d.y)) + fetch(in.uv + vec2<f32>(-d.x, d.y))) * 0.25;
    } else {
        color = fetch(in.uv);
    }
    return vec4<f32>(shown(color), 1.0);
}

// The picture as seen through frosted glass: samples on a spiral, fewer and lighter towards its edge.
@fragment
fn soft(in: Vertex) -> @location(0) vec4<f32> {
    var sum = vec3<f32>(0.0);
    var weights = 0.0;
    for (var i = 0; i < 40; i += 1) {
        let far = sqrt((f32(i) + 0.5) / 40.0);
        let turn = f32(i) * 2.39996;
        let weight = exp(-2.0 * far * far);
        let place = in.uv + vec2<f32>(cos(turn), sin(turn) * 16.0 / 9.0) * far * 0.055;
        sum += fetch(clamp(place, vec2<f32>(0.0), vec2<f32>(1.0))) * weight;
        weights += weight;
    }
    return vec4<f32>(shown(sum / weights), 1.0);
}
