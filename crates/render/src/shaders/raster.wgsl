@fragment fn ink(edge: Edge) -> @location(0) vec4f {
    let sdf=projected_distance(edge);
    let aa = clamp(0.5-sdf,0.,min(1.,2.*max(edge.a.z,edge.b.z)));
    let coverage = select(select(0., 1., sdf <= 0.), aa, edge.modes.y > 0.5);
    return vec4f(mix(vec3f(1),vec3f(0.09,0.11,0.14),coverage),1.);
}
