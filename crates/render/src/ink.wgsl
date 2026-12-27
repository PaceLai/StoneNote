// Each instance covers one raw segment, including zero-length taps.
struct Edge {
    @builtin(position) pos: vec4f,
    @location(0) a: vec3f,
    @location(1) b: vec3f,
}
@vertex fn vertex(@builtin(vertex_index) i:u32, @location(0) start_pt:vec3f,
    @location(1) end_pt:vec3f, @location(2) origin:vec2f, @location(3) scale:f32,
    @location(4) viewport:vec2f) -> Edge {
    let a = vec3f(origin + start_pt.xy * scale, start_pt.z * scale);
    let b = vec3f(origin + end_pt.xy * scale, end_pt.z * scale);
    let delta = b.xy-a.xy;
    let axis = select(vec2f(1,0), delta/max(length(delta),0.00001),length(delta)>0.00001);
    let side = vec2f(-axis.y,axis.x);
    let r = max(a.z,b.z)+1.0;
    let right = i == 1u || i == 4u || i == 5u;
    let bottom = i == 2u || i == 3u || i == 5u;
    let xy = select(a.xy-axis*r,b.xy+axis*r,right) + side*select(-r,r,bottom);
    return Edge(vec4f(xy/viewport*vec2f(2,-2)+vec2f(-1,1),0,1), a,b);
}
@fragment fn ink(edge: Edge) -> @location(0) vec4f {
    let v = edge.b.xy-edge.a.xy;
    let p = edge.pos.xy-edge.a.xy;
    let t = clamp(dot(p,v)/max(dot(v,v),0.000001),0.0,1.0);
    let radius = mix(edge.a.z,edge.b.z,t);
    let sdf = min(length(p-v*t)-radius,min(length(p)-edge.a.z,length(p-v)-edge.b.z));
    let coverage = clamp(0.5-sdf,0.,min(1.,2.*max(edge.a.z,edge.b.z)));
    return vec4f(mix(vec3f(1),vec3f(0.09,0.11,0.14),coverage),1.);
}
