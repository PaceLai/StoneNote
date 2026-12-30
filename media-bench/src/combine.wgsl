// Restricted benchmark: white paper with monochrome black ink is a
// transmittance mask. This is not the general colour/highlighter algorithm.
@group(0) @binding(0) var pdf: texture_2d<f32>;
@group(0) @binding(1) var ink: texture_2d<f32>;
@vertex fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let corners = array(vec2f(-1,-1),vec2f(3,-1),vec2f(-1,3));
    return vec4f(corners[i],0,1);
}
@fragment fn combine(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let p = vec2i(pos.xy);
    return vec4f(textureLoad(pdf,p,0).rgb * textureLoad(ink,p,0).r, 1);
}
