struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) tint: f32,
}

@vertex fn vertex(@location(0) pos: vec2f, @location(1) tint: f32) -> Vertex {
    return Vertex(vec4f(pos, 0, 1), tint);
}

@fragment fn paint(v: Vertex) -> @location(0) vec4f {
    return vec4f(mix(vec3f(1), vec3f(0.00, 0.42, 0.38), v.tint), 1);
}
