// Physical pixel coordinates throughout. All values are constant per sheet.
struct Sheet {
    @builtin(position) pos: vec4f,
    @location(0) @interpolate(flat) base: vec4f,    // paper RGB, pattern
    @location(1) @interpolate(flat) ink: vec4f,     // primary RGB, opacity
    @location(2) @interpolate(flat) accent: vec4f,  // secondary RGB, mark width
    @location(3) @interpolate(flat) repeat: vec4f,  // phase, period, reciprocal
    @location(4) @interpolate(flat) bounds: vec4f,  // left, header, right, bottom
    @location(5) @interpolate(flat) parts: vec4f,   // divider X/Y, double line gap, fade
}

@vertex fn sheet(@builtin(vertex_index) i: u32,
    @location(0) base: vec4f, @location(1) ink: vec4f, @location(2) accent: vec4f,
    @location(3) period: vec4f, @location(4) bounds: vec4f, @location(5) parts: vec4f) -> Sheet {
    let xy = array(vec2f(-1,-1), vec2f(3,-1), vec2f(-1,3));
    return Sheet(vec4f(xy[i],0,1), base, ink, accent, period, bounds, parts);
}

// Exact pixel overlap of a stripe, including widths smaller than a pixel.
fn stripe(d: f32, w: f32) -> f32 {
    return clamp(0.5 + w*0.5 - abs(d), 0.0, min(w, 1.0));
}
fn span(p: f32, a: f32, b: f32) -> f32 {
    return clamp(min(p+0.5,b) - max(p-0.5,a), 0.0, 1.0);
}
fn disc(d: vec2f, w: f32) -> f32 {
    // For tiny dots use an equal-area footprint to avoid flicker while panning.
    let side = w * 0.88622693;
    let small = stripe(d.x, side) * stripe(d.y, side);
    let circle = clamp(0.5 + w*0.5 - length(d), 0.0, 1.0);
    return mix(small, circle, smoothstep(0.8, 1.6, w));
}

@fragment fn paper(s: Sheet) -> @location(0) vec4f {
    let kind = u32(s.base.w);
    if kind == 0u { return vec4f(s.base.rgb, 1.0); }
    let p = s.pos.xy;
    let w = s.accent.w;
    let q = p + s.repeat.xy;
    let d = q - round(q * s.repeat.w) * s.repeat.z;
    let fade = s.parts.w;
    let b = s.bounds;
    let rule = stripe(d.y, w) * fade;
    var primary = 0.0;
    var secondary = 0.0;
    switch kind {
        case 1u: { primary = select(0.0, rule, p.y >= b.y); }
        case 2u: { primary = max(rule, stripe(d.x, w) * fade); }
        case 3u: {
            let center = p - d;
            if all(center >= b.xy) && all(center <= b.zw) {
                primary = disc(d, w) * fade;
            }
        }
        case 4u: {
            let across = span(p.x, b.x, b.z);
            let below = span(p.y, b.y + 0.5*s.repeat.z, b.w);
            primary = rule * across * below;
            let delta = p.y - b.y;
            secondary = max(stripe(delta, w), stripe(delta+s.parts.z, w)) * across;
        }
        case 5u: {
            primary = select(0.0, rule, p.y >= b.y);
            secondary = stripe(p.x - s.parts.x, w);
        }
        case 6u: {
            let cue = s.parts.x;
            let summary = s.parts.y;
            let across = span(p.x, b.x, b.z);
            let down = span(p.y, b.y, summary);
            primary = rule * span(p.x, cue, b.z) * down;
            let horizontal = max(stripe(p.y - b.y, w), stripe(p.y - summary, w));
            secondary = max(horizontal * across, stripe(p.x - cue, w) * down * across);
        }
        default: {}
    }
    // The accent takes precedence at crossings without stacking opacity.
    let amount = max(primary, secondary);
    let marks = s.ink.rgb * (amount - secondary) + s.accent.rgb * secondary;
    return vec4f(s.base.rgb * (1.0 - s.ink.w * amount) + s.ink.w * marks, 1.0);
}
