// The blurred pictures of the ground that `glass.wgsl` looks at. `srgb_encode` is Rune's.
//
// Colours are counted as the screen counts them, from 0 to 1, in every picture made here.

struct Pass {
    // The cells in use of the picture that is read
    read: vec2f,
    // Along which way to blur, how wide in cells, and how many cells become one
    way: vec2f,
    sigma: f32,
    times: f32,
    // Pixels to a cell, and cells beyond each side
    step: f32,
    beyond: f32,
    // The part of the ground that is known: two corners, in pixels
    known: vec4f,
    // Where the first cell begins in the ground, in pixels
    grid: vec2f,
    // What lies behind a ground that lets light through, and whether the ground is linear light
    behind: f32,
    linear_light: f32,
}

@group(0) @binding(0) var<uniform> pass_: Pass;
@group(0) @binding(1) var picture: texture_2d<f32>;
@group(0) @binding(2) var soft: sampler;
@group(0) @binding(3) var ground: texture_2d<f32>;

@vertex
fn whole(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4f(corner.x * 2.0 - 1.0, 1.0 - corner.y * 2.0, 0.0, 1.0);
}

// The ground at a place, in pixels. Beyond what is known of it the outermost pixels go on.
fn ground_at(at: vec2f) -> vec3f {
    let inside = clamp(at, pass_.known.xy + 0.5, pass_.known.zw - 0.5);
    let color = textureSampleLevel(ground, soft, inside / vec2f(textureDimensions(ground)), 0.0);
    let shown = select(color.rgb, srgb_encode(color.rgb), pass_.linear_light > 0.5);
    return shown + (1.0 - color.a) * pass_.behind;
}

fn picture_at(cell: vec2f) -> vec4f {
    let inside = clamp(cell, vec2f(0.5), pass_.read - 0.5);
    return textureSampleLevel(picture, soft, inside / vec2f(textureDimensions(picture)), 0.0);
}

// Makes the ground `step` times smaller. Each look between two pixels takes in four of them. A cell
// that reaches beyond what is known of the ground shows the part that is known.
@fragment
fn shrink(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let first = pass_.grid + floor(at.xy) * pass_.step;
    let looks = max(i32(pass_.step) / 2, 1);
    let wide = pass_.step / f32(looks);
    var sum = vec3f(0.0);
    var all = 0.0;
    for (var y = 0; y < looks; y++) {
        for (var x = 0; x < looks; x++) {
            let place = first + (vec2f(f32(x), f32(y)) + 0.5) * wide;
            if (x == 0 || place.x < pass_.known.z) && (y == 0 || place.y < pass_.known.w) {
                sum += ground_at(place);
                all += 1.0;
            }
        }
    }
    return vec4f(sum / all, 1.0);
}

// Makes the small picture smaller still, with cells all around that show the outermost pixels.
@fragment
fn shrink_again(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let first = (floor(at.xy) - pass_.beyond) * pass_.times;
    let looks = max(i32(pass_.times) / 2, 1);
    let wide = pass_.times / f32(looks);
    var sum = vec3f(0.0);
    for (var y = 0; y < looks; y++) {
        for (var x = 0; x < looks; x++) {
            let cell = first + (vec2f(f32(x), f32(y)) + 0.5) * wide;
            let place = pass_.grid + cell * pass_.step;
            if any(place < pass_.known.xy) || any(place > pass_.known.zw) {
                // Four looks along the edge, as one would miss what repeats there
                for (var k = 0; k < 4; k++) {
                    let along = (f32(k) - 1.5) * wide * pass_.step / 4.0;
                    sum += ground_at(place + along) / 4.0;
                }
            } else {
                sum += picture_at(cell).rgb;
            }
        }
    }
    return vec4f(sum / f32(looks * looks), 1.0);
}

// A bell curve along one way. Each look between two cells takes in both by their weight.
@fragment
fn blur(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let sigma = max(pass_.sigma, 0.01);
    let weight = -0.5 / (sigma * sigma);
    var sum = picture_at(at.xy).rgb;
    if sigma < 0.6 {
        // A bell curve read at so few cells is too narrow: both neighbours count as much as it takes
        let side = sigma * sigma / (2.0 - 2.0 * sigma * sigma);
        let both = picture_at(at.xy + pass_.way).rgb + picture_at(at.xy - pass_.way).rgb;
        return vec4f((sum + both * side) / (1.0 + 2.0 * side), 1.0);
    }
    var all = 1.0;
    let far = min(ceil(sigma * 3.0), 32.0);
    for (var k = 1.0; k <= far; k += 2.0) {
        let one = exp(k * k * weight);
        let other = exp((k + 1.0) * (k + 1.0) * weight);
        let both = one + other;
        let away = pass_.way * (k + other / max(both, 1e-20));
        sum += (picture_at(at.xy + away).rgb + picture_at(at.xy - away).rgb) * both;
        all += 2.0 * both;
    }
    return vec4f(sum / all, 1.0);
}
