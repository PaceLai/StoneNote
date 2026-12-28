// Shared geometry_distance and AA function are imported from the production shader.
@fragment fn ink(edge: Edge) -> @location(0) vec4f {
    return vec4f(mix(vec3f(1),vec3f(0.09,0.11,0.14),coverage_at(edge)),1.);
}

@fragment fn direct(edge: Edge) -> @location(0) vec4f {
    let a = edge.color.a * coverage_at(edge);
    return vec4f(edge.color.rgb * a, a);
}

// Diagnostic: what if only the fixed RGB in the original Min shader changed?
@fragment fn color_min(edge: Edge) -> @location(0) vec4f {
    let a = edge.color.a * coverage_at(edge);
    return vec4f(mix(vec3f(1), edge.color.rgb, a), 1.);
}
