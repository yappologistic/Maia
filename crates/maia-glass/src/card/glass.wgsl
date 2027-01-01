// Glass painted by the graphics card: the same as `cpu` does, from the same numbers. `clip_alpha`
// and `srgb_encode` are Rune's.

struct Piece {
    // Where the piece begins in the picture drawn to, and its size, in whole pixels
    at: vec2f,
    size: vec2f,
    // Top left, top right, bottom right, bottom left
    radii: vec4f,
    scale: f32,
    smooth_corners: f32,
    opacity: f32,
    linear_light: f32,
    lens_depth: f32,
    lens_reach: f32,
    oval: f32,
    rim_oval: f32,
    rim_level: f32,
    rim_slope: f32,
    rim_chroma: f32,
    rim_share: f32,
    rim_around: f32,
    rim_width: f32,
    rim_edge: f32,
    rim_fall: f32,
    level: vec3f,
    chroma: f32,
    slope: vec3f,
    chroma_slope: f32,
    add: vec3f,
    keep: f32,
    thick: f32,
    dark: f32,
    curved: f32,
    fine: f32,
    sharp_edge: f32,
    sharp_middle: f32,
    strength: f32,
    far: f32,
    middle: f32,
    wide: f32,
    behind: f32,
    step: f32,
    grid: vec2f,
    small: vec2f,
    known: vec4f,
    far_size: vec2f,
    far_step: f32,
    beyond: f32,
    curve: array<vec4f, 5>,
    layers: array<vec4f, 4>,
    // What a bar lays over content: the colour, whether it does and ends at a line (1) or not (2),
    // at which side it is, where it ends, how much there is, and how that falls
    veil: vec3f,
    veil_kind: f32,
    veil_foot: f32,
    veil_end: f32,
    veil_share: f32,
    veil_half: f32,
    veil_fall: f32,
    veil_from: f32,
    veil_over: f32,
    veil_times: f32,
    veil_less: f32,
    // How many pixels at each side are there for a line beyond the edge, and how far that goes
    grown: f32,
    rim_beyond: f32,
    clip: vec4f,
    fade: vec4<u32>,
    // Where the picture drawn to begins in the window, and its size
    origin: vec2f,
    target_size: vec2f,
}

@group(0) @binding(0) var<uniform> piece: Piece;
@group(0) @binding(1) var behind_it: texture_2d<f32>;
@group(0) @binding(2) var look: sampler;
@group(0) @binding(3) var middle_picture: texture_2d<f32>;
@group(0) @binding(4) var wide_picture: texture_2d<f32>;
@group(0) @binding(5) var far_picture: texture_2d<f32>;

const SMOOTH: f32 = 1.5286648;
const CURVE: vec4f = vec4f(1.1460229, -0.3757316, 0.3079661, -0.07724354);
const WEIGHTS: vec3f = vec3f(0.2126, 0.7152, 0.0722);

@vertex
fn placed(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u));
    let at = (piece.at + corner * piece.size) / piece.target_size;
    return vec4f(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0, 0.0, 1.0);
}

fn from_corner(reach: f32, at: vec2f) -> vec3f {
    let to = vec2f(reach) - at;
    return vec3f(to, length(to));
}

// How deep the point `at` from a corner lies, and which way is out.
fn near(radius_asked: f32, at: vec2f) -> vec3f {
    let room = min(piece.size.x, piece.size.y) / 2.0;
    let radius = clamp(radius_asked, 0.0, room);
    let straight = min(at.x, at.y);
    let round = from_corner(radius, at);
    var depth = straight;
    if round.x > 0.0 && round.y > 0.0 {
        depth = radius - round.z;
    }
    var reach = radius;
    if piece.smooth_corners > 0.5 && radius > 0.0 {
        let wide = radius * SMOOTH;
        reach = min(wide, room);
        let gentle = from_corner(wide, at);
        var smooth_depth = straight;
        if gentle.x > 0.0 && gentle.y > 0.0 {
            let turn = atan2(gentle.y, gentle.x) * 1.2732395 - 1.0;
            let t = turn * turn;
            let curve = ((CURVE.w * t + CURVE.z) * t + CURVE.y) * t + CURVE.x;
            smooth_depth = wide * curve - gentle.z;
        }
        let share = clamp((room / radius - 1.0) / (SMOOTH - 1.0), 0.0, 1.0);
        depth = mix(depth, smooth_depth, share);
    }
    let out = from_corner(reach, at);
    if out.x > 0.0 && out.y > 0.0 && out.z > 0.0 {
        return vec3f(depth, out.xy / out.z);
    }
    return vec3f(depth, select(vec2f(0.0, 1.0), vec2f(1.0, 0.0), at.x <= at.y));
}

fn turned(out: vec2f, place: vec2f, share: f32) -> vec2f {
    let far = length(place);
    if share <= 0.0 || far <= 0.0 {
        return out;
    }
    let both = out * (1.0 - share) + place / far * share;
    let long = length(both);
    return select(out, both / max(long, 1e-9), long > 0.0);
}

// How far inside the piece a point is, from 0 at the edge to 1 in the middle.
fn inside_of(at: vec2f) -> f32 {
    let half = piece.size / 2.0;
    let room = max(min(half.x, half.y), 1.0);
    let most = max(max(piece.radii.x, piece.radii.y), max(piece.radii.z, piece.radii.w));
    let radius = clamp(most, 0.0, room);
    let to = abs(at - half) - half + radius;
    let out = length(max(to, vec2f(0.0))) + min(max(to.x, to.y), 0.0) - radius;
    return clamp(-out / room, 0.0, 1.0);
}

fn ground_here(at: vec2f) -> vec3f {
    let inside = clamp(at, piece.known.xy + 0.5, piece.known.zw - 0.5);
    let color = textureSampleLevel(behind_it, look, inside / vec2f(textureDimensions(behind_it)), 0.0);
    let shown = select(color.rgb, srgb_encode(color.rgb), piece.linear_light > 0.5);
    return shown + (1.0 - color.a) * piece.behind;
}

fn cell_of(picture_: texture_2d<f32>, cell: vec2f, used: vec2f) -> vec3f {
    let inside = clamp(cell, vec2f(0.5), used - 0.5);
    return textureSampleLevel(picture_, look, inside / vec2f(textureDimensions(picture_)), 0.0).rgb;
}

// One line of the numbers of thick glass over two grounds.
fn sum(line: vec4f, here: f32, there: f32) -> f32 {
    return line.x + line.y * here + (line.z + line.w * here) * there;
}

fn along(l: f32) -> f32 {
    let at = clamp(l * 16.0, 0.0, 16.0);
    let first = u32(at);
    let second = min(first + 1u, 16u);
    let one = piece.curve[first / 4u][first % 4u];
    let other = piece.curve[second / 4u][second % 4u];
    return mix(one, other, fract(at));
}

fn tone(color: vec3f, far: vec3f) -> vec3f {
    let here = dot(color, WEIGHTS);
    var glass = piece.level + piece.slope * here
        + (color - here) * (piece.chroma + piece.chroma_slope * here);
    if piece.curved > 0.5 {
        glass += along(here);
    }
    if piece.thick > 0.0 {
        let there = dot(far, WEIGHTS);
        if piece.dark > 0.5 {
            let squares = piece.layers[1];
            let level = sum(piece.layers[0], here, there)
                + squares.z * here * here + squares.w * there * there;
            let deep = level + (color - here) * sum(piece.layers[2], here, there)
                + (far - there) * sum(piece.layers[3], here, there);
            glass = mix(glass, deep, piece.thick);
        } else {
            let share = clamp(sum(piece.layers[0], here, there), 0.0, 1.0) * piece.thick;
            let level = sum(piece.layers[1], here, there);
            let layer = level + (far - there) * sum(piece.layers[2], here, there);
            glass = mix(
                clamp(glass, vec3f(0.0), vec3f(piece.layers[3].x)),
                clamp(layer, vec3f(0.0), vec3f(piece.layers[3].y)),
                share,
            );
        }
    }
    return glass * piece.keep + piece.add;
}

// How many points past the half of the veil a row is, and how much of the veil there is.
fn depth(y: f32) -> vec2f {
    let before = piece.veil_end - select(y, piece.size.y - y, piece.veil_foot > 0.5);
    let past = piece.veil_half - before / piece.scale;
    if piece.veil_kind < 1.5 {
        return vec2f(past, clamp(before + 0.5, 0.0, 1.0));
    }
    let z = -past / piece.veil_fall;
    return vec2f(past, 1.0 / (1.0 + exp(-(0.07056 * z * z + 1.5976) * z)));
}

@fragment
fn glass(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let at = position.xy - piece.at;
    let right = at.x * 2.0 > piece.size.x;
    let low = at.y * 2.0 > piece.size.y;
    let side = select(vec2f(1.0), vec2f(-1.0), vec2<bool>(right, low));
    let corner = select(at, piece.size - at, vec2<bool>(right, low));
    let radius = select(
        select(piece.radii.x, piece.radii.y, right),
        select(piece.radii.w, piece.radii.z, right),
        low,
    );
    var point = near(radius, corner);
    point.x -= piece.grown;
    let place = max(1.0 - corner / (piece.size / 2.0), vec2f(0.0));
    var bend = 0.0;
    if piece.lens_depth > 0.0 {
        let t = clamp(1.0 - max(point.x, 0.0) / piece.lens_depth, 0.0, 1.0);
        bend = piece.lens_reach * (1.0 - sqrt(max(1.0 - t * t, 0.0)));
    }
    let seen = at + side * turned(point.yz, place, piece.oval) * bend;

    let inside = inside_of(seen);
    var sharp = clamp(mix(piece.sharp_edge, piece.sharp_middle, inside), 0.0, 1.0);
    let sigma = piece.strength * (0.5 + 0.5 * inside);
    let room = piece.wide * piece.wide - piece.middle * piece.middle;
    var wide = 0.0;
    if room > 0.0 {
        wide = clamp((sigma * sigma - piece.middle * piece.middle) / room, 0.0, 1.0 - sharp);
    }
    let veil = depth(at.y);
    if piece.veil_kind > 1.5 {
        let clear = (veil.x - piece.veil_from + piece.veil_over) / piece.veil_over;
        sharp = clamp(clear, 0.0, 1.0);
        wide = clamp(veil.y * piece.veil_times - piece.veil_less, 0.0, 1.0) * (1.0 - sharp);
    }
    let pixel = piece.at + seen;
    let cell = (pixel - piece.grid) / piece.step;
    var color = cell_of(middle_picture, cell, piece.small) * (1.0 - sharp - wide);
    if wide > 0.0 {
        color += cell_of(wide_picture, cell, piece.small) * wide;
    }
    if sharp > 0.0 {
        if piece.fine > 0.5 {
            color += ground_here(pixel) * sharp;
        } else {
            let around = ground_here(pixel + vec2f(-0.5, -0.5)) + ground_here(pixel + vec2f(0.5, -0.5))
                + ground_here(pixel + vec2f(-0.5, 0.5)) + ground_here(pixel + vec2f(0.5, 0.5));
            color += around * 0.25 * sharp;
        }
    }
    var far = vec3f(0.0);
    if piece.far > 0.0 {
        far = cell_of(far_picture, cell / piece.far_step + piece.beyond, piece.far_size);
    }
    var shown = clamp(tone(color, far), vec3f(0.0), vec3f(1.0));
    var painted = 1.0;
    if piece.veil_kind > 0.5 {
        let fading = piece.veil_kind > 1.5;
        painted = select(veil.y, 1.0, fading);
        shown = mix(shown, piece.veil, piece.veil_share * select(1.0, veil.y, fading));
    }

    if piece.rim_share > 0.0 {
        let points = point.x / piece.scale;
        let inner = clamp((piece.rim_width - points) * piece.scale + 0.5, 0.0, 1.0);
        var light = piece.rim_share * inner * max(piece.rim_edge - piece.rim_fall * max(points, 0.0), 0.0);
        if piece.rim_around < 0.5 {
            let out = turned(point.yz, place, piece.rim_oval);
            let toward = select(out.x - out.y, out.x + out.y, right == low);
            let t = clamp((abs(toward) * 0.70710678 - 0.38) * 2.0, 0.0, 1.0);
            light *= t * t * (3.0 - 2.0 * t);
        }
        let l = dot(shown, WEIGHTS);
        let bright = min(piece.rim_level + piece.rim_slope * l + (shown - l) * piece.rim_chroma, vec3f(1.0));
        shown = clamp(mix(shown, bright, clamp(light, 0.0, 1.0)), vec3f(0.0), vec3f(1.0));
    }

    let cover = painted * clamp(point.x + piece.rim_beyond + 0.5, 0.0, 1.0) * piece.opacity
        * clip_alpha(position.xy + piece.origin, piece.clip, piece.fade);
    if piece.linear_light > 0.5 {
        let low_part = shown / 12.92;
        let high_part = pow((shown + 0.055) / 1.055, vec3f(2.4));
        shown = select(high_part, low_part, shown <= vec3f(0.04045));
    }
    return vec4f(shown * cover, cover);
}
