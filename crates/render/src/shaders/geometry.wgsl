// v0.0.2 baseline: projected width plus round end caps.
fn projected_distance(edge: Edge) -> f32 {
    let v = edge.b.xy-edge.a.xy;
    let p = edge.pos.xy-edge.a.xy;
    let t = clamp(dot(p,v)/max(dot(v,v),0.000001),0.0,1.0);
    let radius = mix(edge.a.z,edge.b.z,t);
    return min(length(p-v*t)-radius,min(length(p)-edge.a.z,length(p-v)-edge.b.z));
}

// The convex hull of the two discs is the exact sweep of a radius that
// changes linearly along a straight segment. Reflect onto the upper half.
fn tangent_distance(edge: Edge) -> f32 {
    let p = edge.pos.xy - edge.a.xy;
    let q = edge.pos.xy - edge.b.xy;
    let axis = edge.basis.xy;
    let d = edge.basis.z;
    let t = edge.tangent;
    if (t.x == 0.0 || d <= 0.00001) {
        return min(length(p) - edge.a.z, length(q) - edge.b.z);
    }
    let local = vec2f(dot(p, axis), abs(dot(p, vec2f(-axis.y, axis.x))));
    // Tangency points project to 0 and d*t.x along the tangent direction.
    let along = dot(local, t);
    if (along <= 0.0) { return length(p) - edge.a.z; }
    if (along >= d * t.x) { return length(q) - edge.b.z; }
    return dot(local, vec2f(-t.y, t.x)) - edge.a.z;
}

fn geometry_distance(edge: Edge) -> f32 {
    if (edge.modes.x > 0.5) { return tangent_distance(edge); }
    return projected_distance(edge);
}
