// Glint: a picture that is worked out for every pixel of it, from a short list of steps.
//
// A theme can't bring a program for the graphics card: one of those can hang the screen, and it isn't a look. What it
// brings is at most 32 steps for a machine of eight registers, each step one of the few things below. Nothing in it
// loops or jumps, so it ends after as many steps as it has, on every pixel. What is in the first register after the
// last step is the pixel's color.
//
// The same steps are run for a small picture of a theme by glint-model (`style/shader/run.rs`): a change to one of
// the two is a change to both.

struct Backdrop {
    // The whole picture: a pixel is counted from its start and its top.
    Bounds bounds;
    Bounds content_mask;
    // How far what lies on it is scrolled, in heights of the picture.
    float2 scroll;
    // Where the pointer is in it, from 0 to 1.
    float2 pointer;
    // How many times as large as they are written its shapes are.
    float zoom;
    float time;
    float opacity;
    // How many steps there are.
    uint steps;
    // The window's color, its accent, its second color, its light and its folders.
    float4 colors[5];
    // Each step in one number: what it does in the lowest six bits, three for its register, six for each of its places.
    uint program[32];
    // The numbers the steps name.
    float4 numbers[32];
};

struct BackdropVertexOutput {
    nointerpolation uint backdrop_id: TEXCOORD0;
    float4 position: SV_Position;
    float2 uv: TEXCOORD1;
    float4 clip_distance: SV_ClipDistance;
};

struct BackdropFragmentInput {
    nointerpolation uint backdrop_id: TEXCOORD0;
    float4 position: SV_Position;
    float2 uv: TEXCOORD1;
};

StructuredBuffer<Backdrop> backdrops: register(t1);

// The least a number is divided by, and the least that is raised to a power.
static const float BACKDROP_LEAST = 1e-6;
// The farthest from nothing a step's outcome is.
static const float BACKDROP_FARTHEST = 1e6;
static const float BACKDROP_TAU = 6.28318530718;
// Where the names begin among the places a step takes a value from, and where the numbers do.
static const uint BACKDROP_NAMED = 8u;
static const uint BACKDROP_NUMBERS = 32u;

BackdropVertexOutput backdrop_vertex(uint vertex_id: SV_VertexID, uint instance_id: SV_InstanceID) {
    float2 unit_vertex = float2(float(vertex_id & 1u), 0.5 * float(vertex_id & 2u));
    uint backdrop_id = batch_start_index + instance_id;
    Bounds bounds = backdrops[backdrop_id].bounds;
    Bounds content_mask = backdrops[backdrop_id].content_mask;

    BackdropVertexOutput output;
    output.position = to_device_position(unit_vertex, bounds);
    output.clip_distance = distance_from_clip_rect(unit_vertex, bounds, content_mask);
    output.uv = unit_vertex;
    output.backdrop_id = backdrop_id;
    return output;
}

// A number that is as good as any other, and the same for the same place.
uint backdrop_hash(int across, int down) {
    uint mixed = (uint(across) * 0x9E3779B1u) ^ (uint(down) * 0x85EBCA77u + 0xC2B2AE3Du);
    mixed ^= mixed >> 15u;
    mixed *= 0x2C1B3C6Du;
    mixed ^= mixed >> 12u;
    mixed *= 0x297A2D39u;
    return mixed ^ (mixed >> 15u);
}

// `hash` as a number from 0 to 1, without the 1.
float backdrop_unit(uint hash) {
    return float(hash >> 8u) / 16777216.0;
}

// The nearest whole number, a half going up.
float backdrop_round(float number) {
    return floor(number + 0.5);
}

// How the corner (`right`, `low`) of a square pulls a point that is `into` it.
float backdrop_corner(int column, int row, float2 into, int right, int low) {
    float turn = backdrop_unit(backdrop_hash(column + right, row + low)) * BACKDROP_TAU;
    return cos(turn) * (into.x - float(right)) + sin(turn) * (into.y - float(low));
}

// Soft noise at a point: 0 to 1, and the same for the same point.
float backdrop_noise(float across, float down) {
    float2 square = floor(float2(across, down));
    float2 into = float2(across, down) - square;
    int column = int(square.x);
    int row = int(square.y);
    float2 eased = into * into * (3.0 - 2.0 * into);
    float first = backdrop_corner(column, row, into, 0, 0);
    float top = first + (backdrop_corner(column, row, into, 1, 0) - first) * eased.x;
    float low = backdrop_corner(column, row, into, 0, 1);
    float foot = low + (backdrop_corner(column, row, into, 1, 1) - low) * eased.x;
    return saturate((top + (foot - top) * eased.y) * 0.70710678 + 0.5);
}

// How far a point is from the nearest of the points that are strewn about, one to a square: 0 to 1.
float backdrop_worley(float across, float down) {
    float2 square = floor(float2(across, down));
    float2 into = float2(across, down) - square;
    int column = int(square.x);
    int row = int(square.y);
    float nearest = 1.0;
    for (int dy = -1; dy <= 1; dy++) {
        for (int dx = -1; dx <= 1; dx++) {
            uint own = backdrop_hash(column + dx, row + dy);
            uint other = ((own << 16u) | (own >> 16u)) * 0x9E3779B1u;
            float2 to = float2(float(dx) + backdrop_unit(own), float(dy) + backdrop_unit(other)) - into;
            nearest = min(nearest, sqrt(dot(to, to)));
        }
    }
    return nearest;
}

// Noise of `sizes` sizes at once, each half as strong and twice as fine as the one before: 0 to 1.
float backdrop_fbm(float across, float down, float sizes) {
    float sum = 0.0;
    float whole = 0.0;
    float fine = 1.0;
    float strong = 0.5;
    float count = clamp(sizes, 1.0, 5.0);
    for (int nth = 0; nth < 5; nth++) {
        if (float(nth) < count) {
            // Each a little aside, or all of them would meet at the squares' corners.
            float aside = 19.1 * float(nth);
            sum += strong * backdrop_noise(across * fine + aside, down * fine + aside);
            whole += strong;
            fine *= 2.0;
            strong *= 0.5;
        }
    }
    return sum / whole;
}

// The angle of a point round the middle, and nothing for the middle itself.
float backdrop_angle(float x, float y) {
    return abs(x) + abs(y) < 1e-20 ? 0.0 : atan2(y, x);
}

// What a step makes of the values it takes.
float4 backdrop_done(uint code, float4 first, float4 second, float4 third) {
    float4 made = first;
    float2 xy = first.xy;
    switch (code) {
        // set
        case 0u: break;
        // add, sub, mul
        case 1u: made = first + second; break;
        case 2u: made = first - second; break;
        case 3u: made = first * second; break;
        // div: nothing where it is divided by nothing
        case 4u: {
            bool4 none = abs(second) < BACKDROP_LEAST;
            made = none ? 0.0 : first / (none ? 1.0 : second);
            break;
        }
        // pow: without its sign
        case 5u: made = pow(max(abs(first), BACKDROP_LEAST), clamp(second, -8.0, 8.0)); break;
        // abs, fract, min, max, sin
        case 6u: made = abs(first); break;
        case 7u: made = first - floor(first); break;
        case 8u: made = min(first, second); break;
        case 9u: made = max(first, second); break;
        case 10u: made = sin(first); break;
        // sinCos
        case 11u: made = float4(sin(first.x), cos(first.x), sin(first.y), cos(first.y)); break;
        // length
        case 12u: made = sqrt(dot(first, first)); break;
        // dot
        case 13u: made = dot(first, second); break;
        // rotate
        case 14u: {
            float sine = sin(second.x);
            float cosine = cos(second.x);
            made = float4(xy.x * cosine - xy.y * sine, xy.x * sine + xy.y * cosine, first.zw);
            break;
        }
        // polar
        case 15u: made = float4(sqrt(dot(xy, xy)), backdrop_angle(xy.x, xy.y) / BACKDROP_TAU + 0.5, 0.0, 0.0); break;
        // fold
        case 16u: {
            float slice = BACKDROP_TAU / clamp(backdrop_round(second.x), 1.0, 64.0);
            float angle = backdrop_angle(xy.x, xy.y);
            float turn = abs(angle - slice * floor(angle / slice) - slice / 2.0);
            float far = sqrt(dot(xy, xy));
            made = float4(far * cos(turn), far * sin(turn), first.zw);
            break;
        }
        // smoothstep: from the first to the second, at the third
        case 17u: {
            float4 way = second - first;
            bool4 flat = abs(way) < BACKDROP_LEAST;
            float4 share = saturate((third - first) / (flat ? 1.0 : way));
            share = flat ? (third >= first ? 1.0 : 0.0) : share;
            made = share * share * (3.0 - 2.0 * share);
            break;
        }
        // mix
        case 18u: made = first + (second - first) * third; break;
        // noise, worley, fbm
        case 19u: made = backdrop_noise(xy.x * second.x, xy.y * second.x); break;
        case 20u: made = backdrop_worley(xy.x * second.x, xy.y * second.x); break;
        case 21u: made = backdrop_fbm(xy.x * second.x, xy.y * second.x, clamp(backdrop_round(third.x), 0.0, 255.0)); break;
        // warp
        case 22u: {
            float pull_x = backdrop_fbm(xy.x + 1.7, xy.y + 9.2, 3.0) * 2.0 - 1.0;
            float pull_y = backdrop_fbm(xy.x + 8.3, xy.y + 2.8, 3.0) * 2.0 - 1.0;
            made = float4(xy.x + second.x * pull_x, xy.y + second.x * pull_y, first.zw);
            break;
        }
        // circle
        case 23u: {
            float2 to = xy - second.xy;
            made = sqrt(dot(to, to)) - third.x;
            break;
        }
        // box
        case 24u: {
            float2 outside = abs(xy - second.xy) - third.xy;
            float2 beyond = max(outside, 0.0);
            made = sqrt(dot(beyond, beyond)) + min(max(outside.x, outside.y), 0.0);
            break;
        }
        // ring
        case 25u: {
            float2 to = xy - second.xy;
            made = abs(sqrt(dot(to, to)) - third.x) - third.y;
            break;
        }
        // line
        case 26u: {
            float2 way = second.zw - second.xy;
            float long_ = max(dot(way, way), BACKDROP_LEAST);
            float share = saturate(dot(xy - second.xy, way) / long_);
            float2 to = xy - (second.xy + way * share);
            made = sqrt(dot(to, to)) - third.x;
            break;
        }
        // palette
        case 27u: made = float4(0.5 + 0.5 * cos(BACKDROP_TAU * (third.xyz * first.x + second.xyz)), 1.0); break;
        // step: 1 where the second is at least the first
        case 28u: made = second >= first ? 1.0 : 0.0; break;
        // clamp
        case 29u: made = min(max(first, second), third); break;
        // pick
        case 30u: {
            float nth = min(clamp(backdrop_round(second.x), 0.0, 255.0), 3.0);
            made = nth < 0.5 ? first.x : (nth < 1.5 ? first.y : (nth < 2.5 ? first.z : first.w));
            break;
        }
        // vec
        case 31u: made = float4(first.x, second.x, third.x, 1.0); break;
        default: break;
    }
    return made;
}

float4 backdrop_fragment(BackdropFragmentInput input): SV_Target {
    uint id = input.backdrop_id;
    Bounds bounds = backdrops[id].bounds;
    float zoom = max(backdrops[id].zoom, BACKDROP_LEAST);
    float aspect = bounds.size.x / max(bounds.size.y, 1.0);
    float2 uv = input.uv;

    // The registers, and after them what has a name: where the pixel is, counted in two ways, the time, the scrolling,
    // the pointer and the five colors.
    float4 values[18];
    for (uint none = 0u; none < 8u; none++) {
        values[none] = 0.0;
    }
    values[8] = float4(uv, 0.0, 0.0);
    values[9] = float4((uv.x - 0.5) * 2.0 * aspect / zoom, (uv.y - 0.5) * 2.0 / zoom, 0.0, 0.0);
    values[10] = backdrops[id].time;
    values[11] = float4(backdrops[id].scroll, 0.0, 0.0);
    values[12] = float4(backdrops[id].pointer, 0.0, 0.0);
    for (uint color = 0u; color < 5u; color++) {
        values[13u + color] = float4(backdrops[id].colors[color].rgb, 1.0);
    }

    uint steps = min(backdrops[id].steps, 32u);
    [loop]
    for (uint nth = 0u; nth < steps; nth++) {
        uint packed = backdrops[id].program[nth];
        uint3 places = uint3(packed >> 9u, packed >> 15u, packed >> 21u) & 63u;
        float4 taken[3];
        for (uint which = 0u; which < 3u; which++) {
            uint place = places[which];
            if (place < BACKDROP_NUMBERS) {
                taken[which] = values[min(place, 17u)];
            } else {
                taken[which] = backdrops[id].numbers[min(place - BACKDROP_NUMBERS, 31u)];
            }
        }
        float4 made = backdrop_done(packed & 63u, taken[0], taken[1], taken[2]);
        // Never a number that the next step can make nothing of.
        bool4 is_number = abs(made) <= 3.0e38;
        values[(packed >> 6u) & 7u] = is_number ? clamp(made, -BACKDROP_FARTHEST, BACKDROP_FARTHEST) : 0.0;
    }

    float3 seen = saturate(values[0].rgb);
    // Between two of the shades a screen has there are steps that are seen where a color changes slowly: a little
    // noise hides them.
    float2 seed = input.position.xy * 0.6180339887;
    float grain = frac(sin(dot(seed, float2(12.9898, 78.233))) * 43758.5453)
        + frac(sin(dot(seed, float2(39.3460, 11.135))) * 24634.6345) - 1.0;
    seen = saturate(seen + grain / 255.0);
    return float4(seen, saturate(backdrops[id].opacity));
}
