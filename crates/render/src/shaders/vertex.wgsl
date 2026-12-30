// Each instance covers one raw segment, including zero-length taps.
struct Edge {
    @builtin(position) pos: vec4f,
    @location(0) a: vec3f,
    @location(1) b: vec3f,
    @location(2) @interpolate(flat) modes: vec2f,
    @location(3) @interpolate(flat) tangent: vec2f,
    @location(4) @interpolate(flat) basis: vec3f,
}
@vertex fn vertex(@builtin(vertex_index) i:u32, @location(0) start_pt:vec3f,
    @location(1) end_pt:vec3f, @location(2) origin:vec2f, @location(3) scale:f32,
    @location(4) viewport:vec2f, @location(5) modes:vec2f, @location(6) tangent:vec2f, @location(7) direction:vec2f) -> Edge {
    let basis = mat2x2f(direction,vec2f(-direction.y,direction.x));
    let a = vec3f(origin + basis * start_pt.xy, start_pt.z * scale);
    let b = vec3f(origin + basis * end_pt.xy, end_pt.z * scale);
    let delta = b.xy-a.xy;
    let axis = select(vec2f(1,0), delta/max(length(delta),0.00001),length(delta)>0.00001);
    let side = vec2f(-axis.y,axis.x);
    let r = max(a.z,b.z)+1.0;
    let right = i == 1u || i == 4u || i == 5u;
    let bottom = i == 2u || i == 3u || i == 5u;
    let xy = select(a.xy-axis*r,b.xy+axis*r,right) + side*select(-r,r,bottom);
    var slope = tangent;
    // Holding width fixed while scaling a stroke changes its external tangent.
    if abs(length(direction)-scale) > scale*0.00001 {
        let rise = (b.z-a.z)/max(length(delta),0.00001);
        slope = vec2f(sqrt(max(0.,1.-rise*rise)),rise);
    }
    return Edge(vec4f(xy/viewport*vec2f(2,-2)+vec2f(-1,1),0,1), a,b,modes,slope,vec3f(axis,length(delta)));
}
