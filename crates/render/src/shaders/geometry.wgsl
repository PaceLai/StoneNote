// v0.0.2 baseline: projected width plus round end caps.
fn projected_distance(edge: Edge) -> f32 {
    let v = edge.b.xy-edge.a.xy;
    let p = edge.pos.xy-edge.a.xy;
    let t = clamp(dot(p,v)/max(dot(v,v),0.000001),0.0,1.0);
    let radius = mix(edge.a.z,edge.b.z,t);
    return min(length(p-v*t)-radius,min(length(p)-edge.a.z,length(p-v)-edge.b.z));
}
