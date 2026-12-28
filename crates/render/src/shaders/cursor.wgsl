struct Overlay {
    @builtin(position) pos: vec4f,
    @location(0) @interpolate(flat) circle: vec4f,
}

@vertex fn vertex(@builtin(vertex_index) i: u32, @location(0) center: vec2f,
                  @location(1) radius_dpi: vec2f, @location(2) viewport: vec2f) -> Overlay {
    let corners = array(vec2f(-1,-1), vec2f(1,-1), vec2f(-1,1),
                        vec2f(-1,1), vec2f(1,-1), vec2f(1,1));
    let extent = radius_dpi.x + 1.5 * radius_dpi.y + 1.0;
    let pixel = center + corners[i] * extent;
    let clip = pixel / viewport * vec2f(2,-2) + vec2f(-1,1);
    return Overlay(vec4f(clip,0,1), vec4f(center, radius_dpi));
}

@fragment fn ring(input: Overlay) -> @location(0) vec4f {
    let distance = length(input.pos.xy - input.circle.xy) - input.circle.z;
    let dpi = input.circle.w;
    // Keep the green line centred on the hit radius, with white contrast over ink.
    let border = clamp(1.5 * dpi + 0.5 - abs(distance), 0.0, 1.0);
    let line = clamp(0.625 * dpi + 0.5 - abs(distance), 0.0, 1.0);
    let tint = select(0.0, 0.08, distance < 0.0);
    let green = vec3f(0.067, 0.373, 0.329);
    return vec4f(mix(vec3f(1), green, max(line, 1.0 - border)), max(border, tint));
}
