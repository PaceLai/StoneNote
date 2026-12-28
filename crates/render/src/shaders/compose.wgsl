// Both the opaque history and the R8 coverage atlas use physical pixels.
@group(0) @binding(0) var source: texture_2d<f32>;

@vertex fn fullscreen(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let xy = array(vec2f(-1,-1), vec2f(3,-1), vec2f(-1,3));
    return vec4f(xy[i], 0, 1);
}
@fragment fn paper() -> @location(0) vec4f {
    return vec4f(1.0);
}
@fragment fn restore(@builtin(position) p: vec4f) -> @location(0) vec4f {
    return textureLoad(source, vec2i(p.xy), 0);
}

struct Quad {
    @builtin(position) pos: vec4f,
    @location(0) @interpolate(flat) offset: vec2f,
    @location(1) @interpolate(flat) color: vec4f,
}
@vertex fn quad(@builtin(vertex_index) i: u32, @location(0) rect: vec4f,
    @location(1) offset: vec2f, @location(2) color: vec4f) -> Quad {
    let right = i == 1u || i == 4u || i == 5u;
    let bottom = i == 2u || i == 3u || i == 5u;
    let p = select(rect.xy, rect.zw, vec2<bool>(right, bottom));
    let size = vec2f(textureDimensions(source));
    return Quad(vec4f(p / size * vec2f(2,-2) + vec2f(-1,1),0,1), offset, color);
}
@fragment fn compose(q: Quad) -> @location(0) vec4f {
    let a = q.color.a * textureLoad(source, vec2i(q.pos.xy) + vec2i(q.offset), 0).r;
    return vec4f(a * q.color.rgb, a);
}
