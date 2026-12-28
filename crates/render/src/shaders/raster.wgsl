fn coverage_at(edge: Edge) -> f32 {
    let sdf=geometry_distance(edge);
    let aa = clamp(0.5-sdf,0.,min(1.,2.*max(edge.a.z,edge.b.z)));
    return select(select(0., 1., sdf <= 0.), aa, edge.modes.y > 0.5);
}

@fragment fn mask(edge: Edge) -> @location(0) f32 {
    return coverage_at(edge);
}
