struct Quad {
    @builtin(position) pos: vec4f,
    @location(0) @interpolate(flat) offset: vec2f,
    @location(1) @interpolate(flat) color: vec4f,
}
@group(0) @binding(0) var masks: texture_2d<f32>;

@vertex fn quad(@builtin(vertex_index) i: u32, @location(0) rect: vec4f,
    @location(1) offset: vec2f, @location(2) color: vec4f) -> Quad {
    let right = i == 1u || i == 4u || i == 5u;
    let bottom = i == 2u || i == 3u || i == 5u;
    let p = select(rect.xy, rect.zw, vec2<bool>(right, bottom));
    let size = vec2f(textureDimensions(masks));
    return Quad(vec4f(p / size * vec2f(2,-2) + vec2f(-1,1),0,1), offset, color);
}

@fragment fn compose(q: Quad) -> @location(0) vec4f {
    let alpha = q.color.a * textureLoad(masks, vec2i(q.pos.xy + q.offset), 0).r;
    return vec4f(alpha * q.color.rgb, alpha);
}
