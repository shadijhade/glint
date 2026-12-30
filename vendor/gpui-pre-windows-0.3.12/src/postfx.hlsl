// Glint: what is done to the picture of the whole window once it is drawn: the glass of an old screen, the dots of
// print, a few shades in place of many, light round what is bright, grain and darker corners. Each is there or not.
// Nothing here moves what is in the window by more than two pixels of the layout, and that only in its corners: what
// is clicked is where it looks to be.
//
// The window as it is drawn is in `t_sprite`. For the light round what is bright, what is bright of it is drawn first,
// at half the size, and the graphics card makes ever smaller copies of that: a copy of half the size is one that is
// blurred twice as far.

struct PostEffects {
    // The glass of an old screen: its lines, the three colors of its dots, its bulge, and the light round what is
    // bright on it.
    float scanlines;
    float mask;
    float curvature;
    float glow;
    // 0 nothing, 1 dots that are larger where it is darker, 2 two inks.
    uint print;
    float print_angle;
    float print_cell;
    float print_offset;
    float4 print_paper;
    float4 print_dark_ink;
    float4 print_color_ink;
    // 0 nothing, 1 a pattern of four by four, 2 one of eight by eight, 3 none that is seen.
    uint dither;
    uint dither_levels;
    float bloom;
    float bloom_threshold;
    float grain;
    float vignette;
    float time;
    // How many pixels of the screen one of the layout has.
    float unit;
    float4 grain_tint;
    float4 vignette_tint;
};

struct PostVertexOutput {
    float4 position: SV_Position;
};

StructuredBuffer<PostEffects> post_effects: register(t1);
// What is bright of the window, at half its size and in smaller copies.
Texture2D<float4> t_post_bright: register(t2);

PostVertexOutput post_vertex(uint vertex_id: SV_VertexID) {
    float2 unit_vertex = float2(float(vertex_id & 1u), 0.5 * float(vertex_id & 2u));
    PostVertexOutput output;
    output.position = float4(unit_vertex * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    return output;
}

// The window's pixel `at`.
float4 post_seen(float2 at) {
    float2 size;
    float levels;
    t_sprite.GetDimensions(0, size.x, size.y, levels);
    return t_sprite.SampleLevel(s_sprite, clamp(at, 0.5, global_viewport_size - 0.5) / size, 0.0);
}

// How bright something has to be to have light round it.
float post_threshold(PostEffects fx) {
    return fx.bloom > 0.0 ? fx.bloom_threshold : 0.6;
}

PostVertexOutput post_bright_vertex(uint vertex_id: SV_VertexID) {
    return post_vertex(vertex_id);
}

// What is bright of the window, for a picture of half its size: each of its pixels is four of the window's.
float4 post_bright_fragment(PostVertexOutput input): SV_Target {
    PostEffects fx = post_effects[0];
    float2 size;
    float levels;
    t_sprite.GetDimensions(0, size.x, size.y, levels);
    float4 color = t_sprite.SampleLevel(s_sprite, input.position.xy * 2.0 / size, 0.0);
    float threshold = post_threshold(fx);
    // What is brighter than the threshold keeps its color, as far as it is brighter.
    float brightest = max(color.r, max(color.g, color.b));
    float over = saturate((brightest - threshold) / max(1.0 - threshold, 0.05));
    return float4(color.rgb * over, 1.0);
}

float post_luma(float3 color) {
    return dot(color, float3(0.299, 0.587, 0.114));
}

// The patterns that shades are strewn by: each place has its turn, in an order that is never two alike side by side.
float post_bayer2(float2 at) {
    at = floor(at);
    return frac(at.x / 2.0 + at.y * at.y * 0.75);
}

float post_bayer4(float2 at) {
    return post_bayer2(0.5 * at) * 0.25 + post_bayer2(at);
}

float post_bayer8(float2 at) {
    return post_bayer4(0.5 * at) * 0.25 + post_bayer2(at);
}

// Noise that is as even as sand.
float post_sand(float2 at) {
    return frac(52.9829189 * frac(dot(at, float2(0.06711056, 0.00583715))));
}

// How much of a pixel a dot of print covers that stands for `ink`, 0 to 1, in rows that go the way of `angle` and are
// `cell` pixels apart.
float post_dot(float2 at, float angle, float cell, float ink) {
    float sine = sin(angle);
    float cosine = cos(angle);
    float2 turned = float2(at.x * cosine + at.y * sine, at.y * cosine - at.x * sine) / cell;
    float2 from_middle = frac(turned) - 0.5;
    // From 0 in the middle of a dot to 1 where four of them meet: a dot has grown over all of it when all is ink.
    float far = dot(from_middle, from_middle) * 2.0;
    float soft = 1.5 / cell;
    return smoothstep(-soft, soft, ink - far);
}

float4 post_fragment(PostVertexOutput input): SV_Target {
    PostEffects fx = post_effects[0];
    float2 pixel = input.position.xy;
    float unit = max(fx.unit, 0.01);
    float whole = max(round(unit), 1.0);
    float2 centered = pixel / global_viewport_size * 2.0 - 1.0;

    // The glass of an old screen bulges: its corners are seen a little nearer the middle than they are.
    float2 at = pixel;
    if (fx.curvature > 0.0) {
        at += centered * dot(centered, centered) * 0.7 * unit * fx.curvature;
    }
    float4 color = post_seen(at);

    // Light round what is bright: near it and far from it.
    float shine = max(fx.bloom, fx.glow);
    if (shine > 0.0) {
        float2 size;
        float levels;
        t_post_bright.GetDimensions(0, size.x, size.y, levels);
        float2 where = clamp(at, 0.5, global_viewport_size - 0.5) * 0.5 / size;
        float3 soft = 0.10 * t_post_bright.SampleLevel(s_sprite, where, 0.0).rgb
            + 0.20 * t_post_bright.SampleLevel(s_sprite, where, 1.0).rgb
            + 0.28 * t_post_bright.SampleLevel(s_sprite, where, 2.0).rgb
            + 0.24 * t_post_bright.SampleLevel(s_sprite, where, 3.0).rgb
            + 0.18 * t_post_bright.SampleLevel(s_sprite, where, 4.0).rgb;
        color.rgb += soft * shine * 1.1;
    }

    // Print.
    if (fx.print != 0u) {
        float cell = max(fx.print_cell * unit, 2.0);
        float3 seen = color.rgb;
        // One ink lies beside the other.
        float3 beside = fx.print_offset > 0.0 ? post_seen(at + float2(fx.print_offset * unit, 0.0)).rgb : seen;
        if (fx.print == 1u) {
            // Each of the three colors in rows of its own, thirty degrees apart.
            seen.r = beside.r;
            float3 inked = float3(
                post_dot(pixel, fx.print_angle, cell, 1.0 - seen.r),
                post_dot(pixel, fx.print_angle + 0.5235988, cell, 1.0 - seen.g),
                post_dot(pixel, fx.print_angle + 1.0471976, cell, 1.0 - seen.b));
            color.rgb = lerp(seen, 1.0 - inked, 0.65);
        } else {
            // One ink for what is dark and one for what has color, on paper.
            float dark = post_dot(pixel, fx.print_angle, cell, 1.0 - post_luma(seen));
            float colorful = max(beside.r, max(beside.g, beside.b)) - min(beside.r, min(beside.g, beside.b));
            float tinted = post_dot(pixel, fx.print_angle + 1.0471976, cell, saturate(colorful * 1.4));
            float3 printed = fx.print_paper.rgb;
            printed = lerp(printed, printed * fx.print_color_ink.rgb, tinted);
            printed = lerp(printed, printed * fx.print_dark_ink.rgb, dark);
            // No paper where the window is seen through.
            color.rgb = lerp(seen, printed * color.a, 0.8);
        }
    }

    // A few shades in place of many.
    if (fx.dither != 0u) {
        float shades = max(float(fx.dither_levels), 2.0) - 1.0;
        float2 place = floor(pixel / whole);
        float turn = fx.dither == 1u ? post_bayer4(place) : (fx.dither == 2u ? post_bayer8(place) : post_sand(place));
        color.rgb = floor(saturate(color.rgb) * shades + turn) / shades;
    }

    // The lines of an old screen, and the three colors of each of its dots. Both leave it as bright as it was.
    if (fx.scanlines > 0.0) {
        float between = 0.5 + 0.5 * cos(6.2831853 * pixel.y / max(round(3.0 * unit), 2.0));
        color.rgb *= (1.0 - fx.scanlines * 0.45 * between) * (1.0 + fx.scanlines * 0.22);
    }
    if (fx.mask > 0.0) {
        float column = fmod(floor(pixel.x / whole), 3.0);
        float3 dots = float3(column < 0.5 ? 1.0 : 0.0, abs(column - 1.0) < 0.5 ? 1.0 : 0.0, column > 1.5 ? 1.0 : 0.0);
        color.rgb *= lerp(1.0, 0.72 + 0.84 * dots, fx.mask);
    }

    // The grain of film: specks of its color, others with each moment.
    if (fx.grain > 0.0) {
        float2 place = floor(pixel / whole) + frac(fx.time * 7.0) * 61.0;
        float speck = frac(sin(dot(place, float2(12.9898, 78.233))) * 43758.5453);
        color.rgb = lerp(color.rgb, fx.grain_tint.rgb * color.a, speck * speck * fx.grain * 0.35);
    }

    // Darker corners, and the dark rim of glass that bulges.
    if (fx.vignette > 0.0) {
        float far = smoothstep(0.45, 1.0, sqrt(dot(centered, centered)) * 0.70710678);
        color.rgb = lerp(color.rgb, fx.vignette_tint.rgb * color.a, far * fx.vignette * 0.7);
    }
    if (fx.curvature > 0.0) {
        float2 edge = abs(centered);
        float rim = max(pow(edge.x, 6.0), pow(edge.y, 6.0)) + 0.35 * pow(edge.x * edge.y, 3.0);
        color.rgb *= 1.0 - fx.curvature * 0.55 * smoothstep(0.5, 1.2, rim);
    }

    // Never more of a color than there is of the pixel.
    return float4(clamp(color.rgb, 0.0, color.a), color.a);
}
