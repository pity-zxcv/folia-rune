// Textured scene panels: sign boards, LED strips, lyric screens, holograms and light pools.
struct Camera {
  view_proj: mat4x4<f32>,
  view: mat4x4<f32>,
};
@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var panel_texture: texture_2d<f32>;
@group(1) @binding(1) var panel_sampler: sampler;

struct VsIn {
  @location(0) corner: vec2<f32>,
  @location(1) uv: vec2<f32>,
  @location(2) m0: vec4<f32>, @location(3) m1: vec4<f32>, @location(4) m2: vec4<f32>, @location(5) m3: vec4<f32>,
  @location(6) tint: vec4<f32>,
  @location(7) uv_rect: vec4<f32>,
  @location(8) params: vec4<f32>,
  @location(9) fx0: vec4<f32>,
  @location(10) fx1: vec4<f32>,
  @location(11) fx2: vec4<f32>,
  @location(12) fx3: vec4<f32>,
  @location(13) fx4: vec4<f32>,
  @location(14) fx5: vec4<f32>,
};
struct VsOut {
  @builtin(position) clip: vec4<f32>,
  @location(0) uv: vec2<f32>,
  @location(1) tint: vec4<f32>,
  @location(2) params: vec4<f32>,
  @location(3) fx0: vec4<f32>,
  @location(4) fx1: vec4<f32>,
  @location(5) fx2: vec4<f32>,
  @location(6) fx3: vec4<f32>,
  @location(7) fx4: vec4<f32>,
  @location(8) fx5: vec4<f32>,
  @location(9) view_normal: vec3<f32>,
};
@vertex fn vs_panel(input: VsIn) -> VsOut {
  let model = mat4x4<f32>(input.m0,input.m1,input.m2,input.m3);
  var out: VsOut;
  out.clip = camera.view_proj * model * vec4<f32>(input.corner, 0.0, 1.0);
  out.uv = input.uv * input.uv_rect.zw + input.uv_rect.xy;
  out.tint = input.tint;
  out.params = input.params;
  out.fx0 = input.fx0;
  out.fx1 = input.fx1;
  out.fx2 = input.fx2;
  out.fx3 = input.fx3;
  out.fx4 = input.fx4;
  out.fx5 = input.fx5;
  let world_normal = normalize((model * vec4<f32>(0.0, 0.0, 1.0, 0.0)).xyz);
  out.view_normal = normalize((camera.view * vec4<f32>(world_normal, 0.0)).xyz);
  return out;
}

fn panel_hash(n: f32) -> f32 {
  return fract(sin(n * 127.1) * 43758.5453);
}
fn holo_hash(n: f32) -> f32 {
  return fract(sin(n * 91.7) * 43758.5453);
}
fn smoothstep_down(edge0: f32, edge1: f32, x: f32) -> f32 {
  return 1.0 - smoothstep(edge1, edge0, x);
}

// Mode 1 is ledStrip.ts's dot-matrix fragment shader. params = mode, scroll, used, window;
// fx0 = vertical dots, panel aspect, brightness, unused. The tint is the blended LED colour.
fn led_strip_color(input: VsOut) -> vec4<f32> {
  let uv = input.uv;
  let dots = input.fx0.x;
  let aspect = input.fx0.y;
  let bright = input.fx0.z;
  let grid = vec2<f32>(floor(dots * aspect), dots);
  let cell = floor(uv * grid);
  let f = fract(uv * grid) - vec2<f32>(0.5);
  let sample_uv = (cell + vec2<f32>(0.5)) / grid;
  let u = fract(input.params.y + sample_uv.x * input.params.w) * input.params.z;
  let a = textureSample(panel_texture, panel_sampler, vec2<f32>(u, sample_uv.y)).r;
  let dot_mask = 1.0 - smoothstep(0.28, 0.42, length(f));
  let off = vec3<f32>(0.025, 0.022, 0.03);
  let on = mix(input.tint.rgb * 0.08, input.tint.rgb * 2.2, a) * bright;
  return vec4<f32>(mix(off, on, dot_mask), 1.0);
}

// Mode 2 is lyricScreen.ts. params = mode, time, glitch, soft edge;
// fx0 = row bottoms xyz + horizontal cell count; fx1 = row reveals xyz + vertical cell count;
// fx2 = lit gain, unlit gain, brightness, peak; fx3 = board base rgb; fx4/fx5 = beat swells.
// The tint carries the moonlight sheen colour. Rust panel UVs are top-down, so the texture
// half select is transposed from the original's flipY WebGL coordinates while the on-screen
// row logic keeps the same top-down y coordinate.
fn lyric_screen_color(input: VsOut) -> vec4<f32> {
  let time = input.params.y;
  let glitch = input.params.z;
  let soft = input.params.w;
  let row_bottom = input.fx0.xyz;
  let cells = vec2<f32>(input.fx0.w, input.fx1.w);
  let reveal_rows = input.fx1.xyz;
  let lit_gain = input.fx2.x;
  let unlit_gain = input.fx2.y;
  let bright = input.fx2.z;
  let peak_level = input.fx2.w;
  let base_colour = input.fx3.rgb;
  let sheen = input.tint.rgb;

  let geom_y = 1.0 - input.uv.y;
  var uv = input.uv;
  let tear = panel_hash(floor(geom_y * 22.0) + floor(time * 24.0) * 7.0);
  uv.x = uv.x + (tear - 0.5) * 0.08 * glitch * step(0.62, tear);

  let cell_uv = vec2<f32>(input.uv.x, geom_y) * cells;
  let per_pixel = fwidth(cell_uv);
  let grid_fade = 1.0 - smoothstep(0.3, 0.55, max(per_pixel.x, per_pixel.y));
  let y = input.uv.y;
  let split = 0.0008 + 0.006 * glitch;
  let unlit = textureSample(panel_texture, panel_sampler, vec2<f32>(uv.x, y * 0.5));
  let lit_r = textureSample(panel_texture, panel_sampler, vec2<f32>(uv.x + split, 0.5 + y * 0.5));
  let lit_g = textureSample(panel_texture, panel_sampler, vec2<f32>(uv.x, 0.5 + y * 0.5));
  let lit_b = textureSample(panel_texture, panel_sampler, vec2<f32>(uv.x - split, 0.5 + y * 0.5));
  var reveal = reveal_rows.z;
  if (y < row_bottom.x) {
    reveal = reveal_rows.x;
  } else if (y < row_bottom.y) {
    reveal = reveal_rows.y;
  }
  let snapped = (floor(input.uv.x * cells.x) + 0.5) / cells.x;
  let on = 1.0 - smoothstep(reveal - soft, reveal + soft, mix(input.uv.x, snapped, grid_fade));

  let edge = smoothstep(0.0, 0.03, input.uv.x)
    * smoothstep_down(1.0, 0.97, input.uv.x)
    * smoothstep(0.0, 0.06, input.uv.y)
    * smoothstep_down(1.0, 0.94, input.uv.y);
  let base = base_colour * (0.92 + 0.08 * (1.0 - y)) * (0.8 + 0.2 * edge);
  var color = mix(base, unlit.rgb * unlit_gain, vec3<f32>(unlit.a));
  let lit_rgb = vec3<f32>(lit_r.r, lit_g.g, lit_b.b) * lit_gain;
  let lit_alpha = vec3<f32>(lit_r.a, lit_g.a, lit_b.a) * on;
  color = mix(color, lit_rgb, lit_alpha);

  let f = fract(cell_uv) - vec2<f32>(0.5);
  let gap = smoothstep_down(0.5, 0.38, abs(f.x)) * smoothstep_down(0.5, 0.36, abs(f.y));
  let stripe = clamp(
    1.6 - abs(vec3<f32>(fract(cell_uv.x) * 3.0) - vec3<f32>(0.5, 1.5, 2.5)) * 1.1,
    vec3<f32>(0.0),
    vec3<f32>(1.0),
  ) * 2.0;
  let mask = gap * mix(vec3<f32>(1.0), stripe, vec3<f32>(0.35)) / 0.78;
  color = color * mix(vec3<f32>(1.0), mask, vec3<f32>(grid_fade * 0.8));

  let roll = fract(geom_y + time * 0.07);
  color = color * (1.0 + 0.045 * exp(-pow((roll - 0.5) * 9.0, 2.0))) * (1.0 - 0.3 * glitch);
  color = color + (panel_hash(dot(floor(cell_uv), vec2<f32>(1.0, 157.0)) + floor(time * 30.0)) - 0.5) * 0.12 * glitch;
  color = max(color * bright, vec3<f32>(0.0));

  let swell_dx = vec4<f32>(input.uv.x) - input.fx4;
  let swell = 1.0 - exp(-dot(input.fx5, vec4<f32>(0.2) + vec4<f32>(0.8) * exp(-swell_dx * swell_dx * 10.0)));
  color = color * (1.0 + 0.85 * swell) + base_colour * 0.5 * swell;
  let peak = max(max(color.r, color.g), color.b);
  color = color * min(1.0, (peak_level + 0.55 * swell) / max(peak, 1e-4));

  let fresnel = pow(1.0 - clamp(input.view_normal.z, 0.0, 1.0), 3.0);
  let glare_pos = input.uv.x * 0.7 + geom_y * 0.9 - 1.05;
  let glare = 1.0 - smoothstep(0.0, 0.22, abs(glare_pos));
  color = color + sheen * (0.035 + 0.22 * fresnel + 0.05 * glare);
  return vec4<f32>(color, 1.0);
}

@fragment fn fs_panel(input: VsOut) -> @location(0) vec4<f32> {
  var uv = input.uv;
  if (input.params.x > 0.5 && input.params.x < 1.5) {
    return led_strip_color(input);
  }
  if (input.params.x > 1.5 && input.params.x < 2.5) {
    return lyric_screen_color(input);
  }
  if (input.params.x > 2.5 && input.params.x < 3.5) {
    // Kowloon hologram mode: params are time, glitch and panel aspect. The texture carries
    // only white text; scanlines, frame, sweep, flicker and text-switch tearing are the
    // original hologram fragment shader, transposed to texture-space y.
    let time = input.params.y;
    let glitch = input.params.z;
    let aspect = input.params.w;
    let hy = 1.0 - uv.y;
    let band = floor(hy * 26.0);
    let tear = holo_hash(band + floor(time * 24.0) * 3.1);
    uv.x = uv.x + (tear - 0.5) * 0.06 * glitch * step(0.55, tear);
    let text = textureSample(panel_texture, panel_sampler, uv).r;
    let scan = 0.82 + 0.18 * sin(hy * 190.0 - time * 8.0);
    let sweep_at = (fract(hy - time * 0.22) - 0.5) * 7.0;
    let sweep = exp(-sweep_at * sweep_at) * 0.35;
    let edge_pos = vec2<f32>(input.uv.x, hy);
    let edge = min(edge_pos, vec2<f32>(1.0) - edge_pos) * vec2<f32>(aspect, 1.0);
    let frame = 1.0 - smoothstep(0.006, 0.016, min(edge.x, edge.y));
    let corner = step(min(edge.x, edge.y), 0.035) * step(max(edge.x, edge.y), 0.12);
    let fill = 0.07 + 0.06 * (1.0 - hy);
    let flicker = 0.9 + 0.1 * holo_hash(floor(time * 14.0));
    let intensity = (text * 1.35 + frame * 0.5 + corner * 0.6 + fill) * scan * flicker
      + sweep * (0.15 + text * 0.4);
    return vec4<f32>(input.tint.rgb * intensity * (1.0 - 0.4 * glitch), 1.0);
  }
  let tex = textureSample(panel_texture, panel_sampler, uv);
  let rgb = tex.rgb * input.tint.rgb;
  return vec4<f32>(rgb, tex.a * input.tint.a);
}
