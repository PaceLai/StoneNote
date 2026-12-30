@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;

struct Vertex {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) bounds: vec4f,
}

@vertex fn quad(@builtin(vertex_index) i: u32, @location(0) top: vec4f,
    @location(1) bottom: vec4f, @location(2) window: vec4f, @location(3) crop: vec4f) -> Vertex {
    let right = i == 1u || i == 4u || i == 5u;
    let lower = i == 2u || i == 3u || i == 5u;
    let edge = select(top, bottom, lower);
    let p = select(edge.xy, edge.zw, right);
    let uv = select(window.xy, window.zw, vec2<bool>(right,lower));
    return Vertex(vec4f(p,0,1), uv, crop);
}

@fragment fn sample_media(v: Vertex) -> @location(0) vec4f {
    // Clamp to the centers of texels intersecting the crop, including
    // sub-pixel crops that cover only part of one texel.
    let size = vec2f(textureDimensions(source));
    let lo = (floor(v.bounds.xy * size) + 0.5) / size;
    let hi = (ceil(v.bounds.zw * size) - 0.5) / size;
    return textureSample(source, linear_sampler, clamp(v.uv, lo, hi));
}

// Placeholders are painted in document order, beneath ink. Draw in physical
// pixels so the outline and warning symbol stay legible on narrow crops.
@fragment fn placeholder(v: Vertex) -> @location(0) vec4f {
    let px = max(fwidth(v.uv), vec2f(1e-7));
    let edge = min(v.uv, 1.0 - v.uv) / px;
    let failed = v.bounds.x > 0.5;
    let paper = select(vec3f(0.93,0.95,0.96), vec3f(1.0,0.94,0.90), failed);
    let line = select(vec3f(0.51,0.61,0.66), vec3f(0.71,0.29,0.11), failed);
    let d = (v.uv - 0.5) / px;
    let radius = min(13.0, 0.30 / max(px.x,px.y));
    let p = d / max(radius, 1.0);
    let ring = abs(length(p) - 0.89) < 0.075;
    let mark = (abs(p.x)<0.085 && p.y > -0.5 && p.y < 0.14)
        || length(p-vec2f(0.0,0.43)) < 0.11;
    let dots = length(p - vec2f(clamp(round(p.x*2.0),-1.0,1.0)*0.5,0.0)) < 0.13;
    let symbol = select(dots,ring || mark,failed);
    return vec4f(select(paper,line,symbol || min(edge.x,edge.y) < 1.25),1.0);
}
