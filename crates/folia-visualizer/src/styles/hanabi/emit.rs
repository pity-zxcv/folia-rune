// The CPU emission driver: one frame of the hanabi unit baked into the workspace-wide mesh
// format (x,y,r,g,b,a triangles), sprite instances for the particle atlas, and glyph
// descriptors for the shared text pipeline. Pixi nested containers are long gone by here —
// frame.rs composed them into per-shot affines, and this layer bakes those affines (plus the
// camera) straight into vertex positions, so the GPU applies exactly one logical→NDC map.
// Collage pieces tessellate once per texture key into a cache (the original cached raster
// textures; lyon triangles are the same idea, resolution-independent), then transform per
// frame. Seek-stable: everything derives from the composed frame, which is pure in time.

use std::collections::HashMap;

use super::collage_plan::{PatchPattern, StickerShape, StripStyle, TapePattern};
use super::collage_shapes::{self, CollagePaint, PaintOp};
use super::collage_view::{CollagePrim, CollageTexKey};
use super::frame::{Affine, SceneFrame, apply};
use super::ornament::OrnamentPrim;
use super::sky;
use super::types::OrnamentLayer;

/// Mesh vertex stride: x, y, r, g, b, a.
pub const MESH_STRIDE: usize = 6;

/// Sprite instance layout (12 floats): centre xy, size wh, rotation, alpha, texture
/// index, pad, tint rgb, pad — grouped in threes for the shader attributes.
pub const SPRITE_FLOATS: usize = 12;

/// Texture indices in the particle atlas.
pub mod tex {
    pub const DOT: f32 = 0.0;
    pub const GLOW: f32 = 1.0;
    pub const STAR4: f32 = 2.0;
    pub const STREAK: f32 = 3.0;
    pub const RING: f32 = 4.0;
    pub const SQUARE: f32 = 5.0;
    pub const TRIANGLE: f32 = 6.0;
    pub const PETAL: f32 = 7.0;
}

pub fn rgb(color: u32) -> [f32; 3] {
    [((color >> 16) & 0xff) as f32 / 255.0, ((color >> 8) & 0xff) as f32 / 255.0, (color & 0xff) as f32 / 255.0]
}

fn push_vertex(mesh: &mut Vec<f32>, x: f64, y: f64, color: [f32; 3], alpha: f64) {
    mesh.extend_from_slice(&[x as f32, y as f32, color[0], color[1], color[2], alpha as f32]);
}

pub fn push_triangle(mesh: &mut Vec<f32>, color: [f32; 3], alpha: f64, points: [(f64, f64); 3]) {
    for (x, y) in points {
        push_vertex(mesh, x, y, color, alpha);
    }
}

/// Triangle-fan a convex polygon around its centroid.
pub fn push_fan(mesh: &mut Vec<f32>, color: [f32; 3], alpha: f64, points: &[(f64, f64)]) {
    if points.len() < 3 {
        return;
    }
    let n = points.len() as f64;
    let (cx, cy) = points.iter().fold((0.0, 0.0), |(ax, ay), p| (ax + p.0 / n, ay + p.1 / n));
    for k in 0..points.len() {
        push_triangle(mesh, color, alpha, [(cx, cy), points[k], points[(k + 1) % points.len()]]);
    }
}

/// Transform a mesh in place by an affine.
pub fn transform_mesh(mesh: &mut [f32], m: Affine) {
    for vertex in mesh.chunks_exact_mut(MESH_STRIDE) {
        let (x, y) = apply(m, vertex[0] as f64, vertex[1] as f64);
        vertex[0] = x as f32;
        vertex[1] = y as f32;
    }
}

/// Scale a mesh's alpha channel in place (transition crossfades, credit fades).
pub fn fade_mesh(mesh: &mut [f32], alpha: f64) {
    for vertex in mesh.chunks_exact_mut(MESH_STRIDE) {
        vertex[5] *= alpha as f32;
    }
}

pub fn sprite(out: &mut Vec<f32>, texture: f32, x: f64, y: f64, w: f64, h: f64, rotation: f64, alpha: f64, tint: u32) {
    let [r, g, b] = rgb(tint);
    out.extend_from_slice(&[
        x as f32,
        y as f32,
        w as f32,
        h as f32,
        rotation as f32,
        alpha as f32,
        texture,
        0.0,
        r,
        g,
        b,
        0.0,
    ]);
}

// ─── Sky ─────────────────────────────────────────────────────────────────

/// The night sky as a vertical gradient mesh: one strip pair per stop transition, camera-free.
pub fn emit_sky(mesh: &mut Vec<f32>, width: f64, height: f64, accent: u32, alpha: f64) {
    let stops = sky::resolve_hanabi_sky_stops(accent);
    if alpha <= 0.0 {
        return;
    }
    for pair in stops.windows(2) {
        let (t0, c0) = pair[0];
        let (t1, c1) = pair[1];
        let y0 = t0 * height;
        let y1 = t1 * height;
        let a = alpha;
        // Two triangles: (0,y0)-(w,y0)-(0,y1), (w,y0)-(w,y1)-(0,y1).
        push_vertex(mesh, 0.0, y0, rgb(c0), a);
        push_vertex(mesh, width, y0, rgb(c0), a);
        push_vertex(mesh, 0.0, y1, rgb(c1), a);
        push_vertex(mesh, width, y0, rgb(c0), a);
        push_vertex(mesh, width, y1, rgb(c1), a);
        push_vertex(mesh, 0.0, y1, rgb(c1), a);
    }
}

// ─── Sprites from the particle systems ───────────────────────────────────

pub fn spark_texture_index(texture: super::burst_plan::SparkTexture) -> f32 {
    use super::burst_plan::SparkTexture;
    match texture {
        SparkTexture::Glow | SparkTexture::Flash => tex::GLOW,
        SparkTexture::Dot => tex::DOT,
        SparkTexture::Star4 => tex::STAR4,
        SparkTexture::Streak => tex::STREAK,
    }
}

fn ambient_texture_index(texture: super::ambient::AmbientTexture) -> f32 {
    use super::ambient::AmbientTexture;
    match texture {
        AmbientTexture::Dot => tex::DOT,
        AmbientTexture::Glow => tex::GLOW,
        AmbientTexture::Star4 => tex::STAR4,
    }
}

fn ornament_texture_index(texture: super::ornament::SpriteTex) -> f32 {
    use super::ornament::SpriteTex;
    match texture {
        SpriteTex::Dot => tex::DOT,
        SpriteTex::Glow => tex::GLOW,
        SpriteTex::Star4 => tex::STAR4,
        SpriteTex::Streak => tex::STREAK,
        SpriteTex::Ring => tex::RING,
        SpriteTex::Square => tex::SQUARE,
        SpriteTex::Triangle => tex::TRIANGLE,
        SpriteTex::Petal => tex::PETAL,
    }
}

/// Everything one composed frame emits, mesh and sprites in screen coordinates with the
/// camera baked in (except the sky and overlay, which live outside the stage).
#[derive(Default)]
pub struct Emission {
    /// Solid geometry inside the stage transform (blocks, collage meshes, ornament strokes).
    pub mesh: Vec<f32>,
    /// Normal-blend sprite instances.
    pub sprites: Vec<f32>,
    /// Additive sprite instances (flashes).
    pub additive: Vec<f32>,
    /// The night sky, screen space, no camera.
    pub sky_mesh: Vec<f32>,
    /// Text glyphs routed through the shared pipeline (ornament stamps, collage lettering).
    pub glyphs: Vec<GlyphEmit>,
}

/// One glyph to draw through the shared text pipeline: the view shapes `text` once and
/// positions the sprite every frame.
#[derive(Debug, Clone)]
pub struct GlyphEmit {
    pub text: String,
    /// The font size the shaping happens at (rest size); scaling beyond it happens through
    /// the sprite's axes.
    pub size: f64,
    pub x: f64,
    pub y: f64,
    pub rotation: f64,
    pub scale_x: f64,
    pub scale_y: f64,
    pub alpha: f64,
    pub tint: u32,
    /// Hollow stroke width as a fraction of `size` (0 fills, matching canvas strokeText).
    pub outline: f32,
    /// Fit cap in local pixels; the view shrinks uniformly when the shaped text is wider.
    pub max_width: Option<f64>,
}

// ─── Collage tessellation cache ──────────────────────────────────────────

/// Tessellated collage piece meshes in texture space, keyed by the painter key's hash. Text
/// ops are collected separately — they draw through the glyph pipeline, positioned relative
/// to the piece's own transform.
pub struct CollageCache {
    meshes: HashMap<u64, CollagePiece>,
}

/// One cached collage texture: tessellated vector artwork plus the text operations that draw
/// through the glyph pipeline, all in paint texture coordinates.
pub struct CollagePiece {
    pub mesh: Vec<f32>,
    pub width: f64,
    pub height: f64,
    pub texts: Vec<PaintOp>,
}

#[derive(Debug, Clone, Hash, PartialEq, Eq)]
struct MeshKey(String);

impl Default for CollageCache {
    fn default() -> Self {
        CollageCache::new()
    }
}

impl CollageCache {
    pub fn new() -> CollageCache {
        CollageCache { meshes: HashMap::new() }
    }

    /// The tessellated piece for a texture key, building it on first use.
    pub fn piece(&mut self, key: &CollageTexKey) -> &CollagePiece {
        let hash = key_hash(key);
        self.meshes.entry(hash).or_insert_with(|| {
            let paint = paint_for(key);
            let mesh = tessellate(&paint);
            let texts = paint.ops.iter().filter(|op| matches!(op, PaintOp::Text { .. })).cloned().collect();
            CollagePiece { mesh, width: paint.width, height: paint.height, texts }
        })
    }
}

fn key_hash(key: &CollageTexKey) -> u64 {
    crate::seed_hash::hash_seed(&format!("{key:?}")) as u64
}

fn paint_for(key: &CollageTexKey) -> CollagePaint {
    match key {
        CollageTexKey::Sticker { shape, color, label } => {
            collage_shapes::paint_sticker(*shape, *color, label.as_deref())
        }
        CollageTexKey::Tape { color, pattern } => collage_shapes::paint_tape(*color, *pattern),
        CollageTexKey::Pattern { pattern } => collage_shapes::paint_pattern(*pattern),
        CollageTexKey::Strip { style, color, thickness } => {
            collage_shapes::paint_strip(*style, *color, *thickness as f64)
        }
        CollageTexKey::Scissors { thickness } => collage_shapes::paint_scissors(*thickness as f64),
        CollageTexKey::Echo { text, color, size, axis_x } => {
            collage_shapes::paint_echo(text, *color, *size as f64, *axis_x)
        }
        CollageTexKey::Sound { text, color, size } => collage_shapes::paint_sound(text, *color, *size as f64),
        CollageTexKey::Icon { name, color, size } => collage_shapes::paint_icon(name, *color, *size as f64, false),
        CollageTexKey::Label { text, color, size } => collage_shapes::paint_label(text, *color, *size as f64),
        // Window buttons tint the shared dot — handled as a sprite upstream; never tessellated.
        CollageTexKey::Dot { .. } => collage_shapes::paint_pattern(PatchPattern::Plain),
        CollageTexKey::UnitDots { color } => collage_shapes::paint_unit_dots(*color),
    }
}

/// Tessellate a paint's fill/stroke ops with lyon into the mesh format (positions only in
/// the buffers; colour bakes per vertex). Text ops route through the glyph pipeline — v1
/// omits them, see the porting doc. Hole rings wind opposite the shell so nonzero cuts them.
fn tessellate(paint: &CollagePaint) -> Vec<f32> {
    use lyon_tessellation::{
        BuffersBuilder, FillOptions, FillRule, FillTessellator, FillVertex, StrokeOptions, StrokeTessellator,
        StrokeVertex, VertexBuffers,
    };
    type Point = lyon_tessellation::math::Point;
    let mut mesh = Vec::new();
    for op in &paint.ops {
        match op {
            PaintOp::Fill { contours, holes, color, alpha } => {
                let rgb = rgb(*color);
                let mut builder = lyon_path::Path::builder();
                for contour in contours {
                    if contour.len() < 3 {
                        continue;
                    }
                    builder.begin(Point::new(contour[0].0 as f32, contour[0].1 as f32));
                    for point in &contour[1..] {
                        builder.line_to(Point::new(point.0 as f32, point.1 as f32));
                    }
                    builder.close();
                }
                for hole in holes {
                    if hole.len() < 3 {
                        continue;
                    }
                    builder.begin(Point::new(hole[0].0 as f32, hole[0].1 as f32));
                    for point in hole[1..].iter().rev() {
                        builder.line_to(Point::new(point.0 as f32, point.1 as f32));
                    }
                    builder.close();
                }
                let path = builder.build();
                let mut buffers: VertexBuffers<Point, u32> = VertexBuffers::new();
                if FillTessellator::new()
                    .tessellate_path(
                        &path,
                        &FillOptions::default().with_fill_rule(FillRule::NonZero),
                        &mut BuffersBuilder::new(&mut buffers, |vertex: FillVertex| vertex.position()),
                    )
                    .is_err()
                {
                    continue;
                }
                for index in buffers.indices.iter() {
                    let point = buffers.vertices[*index as usize];
                    push_vertex(&mut mesh, point.x as f64, point.y as f64, rgb, *alpha);
                }
            }
            PaintOp::Stroke { contours, width, color, alpha } => {
                let rgb = rgb(*color);
                let mut builder = lyon_path::Path::builder();
                for contour in contours {
                    if contour.len() < 2 {
                        continue;
                    }
                    builder.begin(Point::new(contour[0].0 as f32, contour[0].1 as f32));
                    for point in &contour[1..] {
                        builder.line_to(Point::new(point.0 as f32, point.1 as f32));
                    }
                    builder.end(false);
                }
                let path = builder.build();
                let mut buffers: VertexBuffers<Point, u32> = VertexBuffers::new();
                let options = StrokeOptions::default()
                    .with_line_width((*width).max(0.5) as f32)
                    .with_line_cap(lyon_tessellation::LineCap::Round)
                    .with_line_join(lyon_tessellation::LineJoin::Round);
                if StrokeTessellator::new()
                    .tessellate_path(
                        &path,
                        &options,
                        &mut BuffersBuilder::new(&mut buffers, |vertex: StrokeVertex| vertex.position()),
                    )
                    .is_err()
                {
                    continue;
                }
                for index in buffers.indices.iter() {
                    let point = buffers.vertices[*index as usize];
                    push_vertex(&mut mesh, point.x as f64, point.y as f64, rgb, *alpha);
                }
            }
            PaintOp::Text { .. } => {}
        }
    }
    mesh
}

// ─── The frame driver ────────────────────────────────────────────────────

/// The stage affine from the camera offset: pivot at the screen centre, pushed by (dx, dy),
/// scaled and rolled.
pub fn camera_affine(camera: &super::timeline::CameraOffset, width: f64, height: f64) -> Affine {
    let (cx, cy) = (width / 2.0, height / 2.0);
    let (sin, cos) = camera.rotation.sin_cos();
    let s = camera.scale;
    // T(c+d) · R · S · T(-c) — compose directly.
    [
        cos * s,
        sin * s,
        -sin * s,
        cos * s,
        cx + camera.dx - cos * s * cx + sin * s * cy,
        cy + camera.dy - sin * s * cx - cos * s * cy,
    ]
}

/// Multiply every sprite alpha in a buffer (the transition's crossfade).
pub fn fade_sprites(buffer: &mut [f32], alpha: f64) {
    for instance in buffer.chunks_exact_mut(SPRITE_FLOATS) {
        instance[5] *= alpha as f32;
    }
}

/// Bake the shot transform into sprite positions; rotations pick up `rotation_add` (oriented
/// sprites like streaks rotate with the world).
fn bake_sprite(affine: Affine, rotation_add: f64, x: f64, y: f64, rotation: f64) -> (f64, f64, f64) {
    let (sx, sy) = apply(affine, x, y);
    (sx, sy, rotation + rotation_add)
}

/// Emit one composed frame into mesh and sprite buffers. `alpha` scales every channel
/// (transition crossfade); the camera is baked into stage content, never into the sky.
pub fn emit_frame_at(
    frame: &SceneFrame,
    scene: &super::scene::HanabiScene,
    time: f64,
    cache: &mut CollageCache,
    alpha: f64,
    out: &mut Emission,
) {
    let camera = camera_affine(&frame.camera, frame.width, frame.height);
    for s in &frame.ambient_back {
        let (x, y) = apply(camera, s.x, s.y);
        sprite(&mut out.sprites, ambient_texture_index(s.texture), x, y, s.size, s.size, 0.0, s.alpha * alpha, s.tint);
    }
    // Distant shells belong to the ambient back layer, below the collage and the shots.
    for s in &frame.ambient_distant {
        let (x, y) = apply(camera, s.x, s.y);
        let additive = matches!(s.texture, super::burst_plan::SparkTexture::Flash);
        let target = if additive { &mut out.additive } else { &mut out.sprites };
        sprite(target, spark_texture_index(s.texture), x, y, s.width, s.height, s.rotation, s.alpha * alpha, s.tint);
    }
    if let Some(unit) = &frame.unit_collage {
        // Back layer: full-frame dot paper, oversized exactly like the pixi TilingSprite.
        let dots = [CollagePrim::Tile {
            front: false,
            key: CollageTexKey::UnitDots { color: unit.paper },
            cx: frame.width / 2.0,
            cy: frame.height / 2.0,
            width: frame.width * 1.2,
            height: frame.height * 1.2,
            rotation: 0.0,
            tile_x: 0.0,
            tile_y: unit.dots_tile_y,
            alpha: unit.dots_alpha,
        }];
        emit_collage(&dots, camera, 0.0, alpha, cache, out);
    }
    for shot_frame in &frame.shots {
        let affine = super::frame::compose(camera, shot_frame.transform);
        let rotation_add = shot_frame.rotation_add;
        let index = shot_frame.index;
        let shot = &scene.shots[index];
        if let Some(text) = &shot.line_text {
            if !shot.text_hidden {
                let mut mesh = Vec::new();
                super::blocks::emit_blocks(&mut mesh, &text.blocks, time);
                transform_mesh(&mut mesh, affine);
                out.mesh.extend_from_slice(&mesh);
            }
        }
        emit_ornaments(&shot_frame.ornaments_back, affine, rotation_add, alpha, out);
        emit_collage(&shot_frame.collage, affine, rotation_add, alpha, cache, out);
        for s in &shot_frame.sprites {
            let (x, y, rotation) = bake_sprite(affine, rotation_add, s.x, s.y, s.rotation);
            let additive = matches!(s.texture, super::burst_plan::SparkTexture::Flash);
            let target = if additive { &mut out.additive } else { &mut out.sprites };
            sprite(target, spark_texture_index(s.texture), x, y, s.width, s.height, rotation, s.alpha * alpha, s.tint);
        }
        emit_ornaments(&shot_frame.ornaments_front, affine, rotation_add, alpha, out);
    }
    for s in &frame.ambient_front {
        let (x, y) = apply(camera, s.x, s.y);
        sprite(&mut out.sprites, ambient_texture_index(s.texture), x, y, s.size, s.size, 0.0, s.alpha * alpha, s.tint);
    }
    if let Some(unit) = &frame.unit_collage {
        // Front layer: the vertical film rail. Local +x is the rail length; rotating −90°
        // points it up the screen, matching the original TilingSprite.
        let rail = [CollagePrim::Tile {
            front: true,
            key: CollageTexKey::Strip {
                style: StripStyle::Film,
                color: unit.rail_color,
                thickness: unit.rail_thickness.round().max(10.0) as u32,
            },
            cx: unit.rail_x,
            cy: frame.height / 2.0,
            width: unit.rail_length,
            height: unit.rail_thickness,
            rotation: -std::f64::consts::FRAC_PI_2,
            tile_x: unit.rail_tile_x,
            tile_y: 0.0,
            alpha: 0.92,
        }];
        emit_collage(&rail, camera, 0.0, alpha, cache, out);
    }
    if alpha < 1.0 {
        fade_mesh(&mut out.mesh, alpha);
        fade_sprites(&mut out.sprites, alpha);
        fade_sprites(&mut out.additive, alpha);
    }
}

/// Ornament primitives: strokes and fills tessellate into the mesh, sprites instance.
fn emit_ornaments(prims: &[OrnamentPrim], affine: Affine, rotation_add: f64, alpha: f64, out: &mut Emission) {
    for prim in prims {
        match prim {
            OrnamentPrim::Stroke { points, width, color, alpha: a } => {
                let rgb = rgb(*color);
                // Polyline strokes tessellate as round-joined quads segment by segment — few
                // enough points that per-segment quads read identical at these widths.
                emit_polyline(&mut out.mesh, affine, points, *width, rgb, *a * alpha);
            }
            OrnamentPrim::Fill { points, color, alpha: a } => {
                let rgb = rgb(*color);
                let mut fan = Vec::new();
                push_fan(&mut fan, rgb, *a * alpha, points);
                transform_mesh(&mut fan, affine);
                out.mesh.extend_from_slice(&fan);
            }
            OrnamentPrim::Sprite { texture, x, y, width, height, rotation, alpha: a, tint } => {
                let (sx, sy, rot) = bake_sprite(affine, rotation_add, *x, *y, *rotation);
                sprite(
                    &mut out.sprites,
                    ornament_texture_index(*texture),
                    sx,
                    sy,
                    *width,
                    *height,
                    rot,
                    *a * alpha,
                    *tint,
                );
            }
            OrnamentPrim::Glyph { ch, x, y, size, rotation, alpha: a, tint } => {
                let (sx, sy, rot) = bake_sprite(affine, rotation_add, *x, *y, *rotation);
                out.glyphs.push(GlyphEmit {
                    text: ch.to_string(),
                    size: *size,
                    x: sx,
                    y: sy,
                    rotation: rot,
                    scale_x: 1.0,
                    scale_y: 1.0,
                    alpha: a * alpha,
                    tint: *tint,
                    outline: 0.0,
                    max_width: None,
                });
            }
        }
    }
}

/// A polyline as per-segment quads with round caps approximated by the join overlap.
fn emit_polyline(mesh: &mut Vec<f32>, affine: Affine, points: &[(f64, f64)], width: f64, color: [f32; 3], alpha: f64) {
    if points.len() < 2 || width <= 0.0 {
        return;
    }
    let half = width / 2.0;
    for segment in points.windows(2) {
        let (x0, y0) = segment[0];
        let (x1, y1) = segment[1];
        let (dx, dy) = (x1 - x0, y1 - y0);
        let length = (dx * dx + dy * dy).sqrt();
        if length < 1e-6 {
            continue;
        }
        let (nx, ny) = (-dy / length * half, dx / length * half);
        let corners = [(x0 + nx, y0 + ny), (x1 + nx, y1 + ny), (x1 - nx, y1 - ny), (x0 - nx, y0 - ny)];
        let mut quad = Vec::new();
        push_triangle(&mut quad, color, alpha, [corners[0], corners[1], corners[2]]);
        push_triangle(&mut quad, color, alpha, [corners[0], corners[2], corners[3]]);
        transform_mesh(&mut quad, affine);
        mesh.extend_from_slice(&quad);
    }
    // Round caps/joins: a small fan at each interior point and both ends.
    for point in points {
        let cap: Vec<(f64, f64)> = (0..8)
            .map(|k| {
                let angle = std::f64::consts::TAU * k as f64 / 8.0;
                (point.0 + angle.cos() * half, point.1 + angle.sin() * half)
            })
            .collect();
        let mut fan = Vec::new();
        push_fan(&mut fan, color, alpha, &cap);
        transform_mesh(&mut fan, affine);
        mesh.extend_from_slice(&fan);
    }
}

/// Emit one cached piece's text operations after applying the piece's texture-space transform.
/// Canvas text is centred horizontally and vertically; the shared glyph pipeline uses the same
/// centred anchor convention, so only the affine position needs baking here.
fn emit_piece_texts(
    texts: &[PaintOp],
    piece_width: f64,
    piece_height: f64,
    offset_x: f64,
    offset_y: f64,
    scale_x: f64,
    scale_y: f64,
    x: f64,
    y: f64,
    rotation: f64,
    affine: Affine,
    rotation_add: f64,
    alpha: f64,
    out: &mut Emission,
) {
    let (sin, cos) = rotation.sin_cos();
    let hw = piece_width / 2.0;
    let hh = piece_height / 2.0;
    for op in texts {
        let PaintOp::Text { text, px, x: tx, y: ty, max_width, fill, stroke } = op else { continue };
        let lx = (*tx + offset_x - hw) * scale_x;
        let ly = (*ty + offset_y - hh) * scale_y;
        let wx = x + lx * cos - ly * sin;
        let wy = y + lx * sin + ly * cos;
        let (sx, sy) = apply(affine, wx, wy);
        let emit_layer = |out: &mut Emission, tint: u32, layer_alpha: f64, outline: f32| {
            out.glyphs.push(GlyphEmit {
                text: text.clone(),
                size: *px,
                x: sx,
                y: sy,
                rotation: rotation + rotation_add,
                scale_x,
                scale_y,
                alpha: layer_alpha * alpha,
                tint,
                outline,
                max_width: *max_width,
            });
        };
        if let Some((tint, a, width)) = stroke {
            emit_layer(out, *tint, *a, (*width / *px) as f32);
        }
        if let Some((tint, a)) = fill {
            emit_layer(out, *tint, *a, 0.0);
        }
    }
}

/// Collage pieces: rects fan directly; sprites draw their cached tessellation transformed
/// into place; tiles repeat the pattern across the region (centre-clipped approximation).
pub(super) fn emit_collage(
    prims: &[CollagePrim],
    affine: Affine,
    rotation_add: f64,
    alpha: f64,
    cache: &mut CollageCache,
    out: &mut Emission,
) {
    for prim in prims {
        match prim {
            CollagePrim::Rect { cx, cy, width, height, rotation, color, alpha: a, .. } => {
                let hw = width / 2.0;
                let hh = height / 2.0;
                let (sin, cos) = rotation.sin_cos();
                let corner = |lx: f64, ly: f64| (cx + lx * cos - ly * sin, cy + lx * sin + ly * cos);
                let corners = [corner(-hw, -hh), corner(hw, -hh), corner(hw, hh), corner(-hw, hh)];
                let mut mesh = Vec::new();
                push_triangle(&mut mesh, rgb(*color), *a * alpha, [corners[0], corners[1], corners[2]]);
                push_triangle(&mut mesh, rgb(*color), *a * alpha, [corners[0], corners[2], corners[3]]);
                transform_mesh(&mut mesh, affine);
                out.mesh.extend_from_slice(&mesh);
            }
            CollagePrim::Sprite { key, x, y, scale_x, scale_y, rotation, alpha: a, .. } => {
                if let CollageTexKey::Dot { color } = key {
                    let tint = *color;
                    let (sx, sy, rot) = bake_sprite(affine, rotation_add, *x, *y, *rotation);
                    let side = 12.0 * scale_x.max(*scale_y);
                    sprite(&mut out.sprites, tex::DOT, sx, sy, side, side, rot, *a * alpha, tint);
                    continue;
                }
                let piece = cache.piece(key);
                let (hw, hh) = (piece.width / 2.0, piece.height / 2.0);
                let (sin, cos) = rotation.sin_cos();
                let mut placed = piece.mesh.clone();
                // Texture space → centred, scaled, rotated, translated — baked vertex by vertex.
                for vertex in placed.chunks_exact_mut(MESH_STRIDE) {
                    let lx = (vertex[0] as f64 - hw) * scale_x;
                    let ly = (vertex[1] as f64 - hh) * scale_y;
                    vertex[0] = (x + lx * cos - ly * sin) as f32;
                    vertex[1] = (y + lx * sin + ly * cos) as f32;
                    vertex[5] *= (*a * alpha) as f32;
                }
                transform_mesh(&mut placed, affine);
                out.mesh.extend_from_slice(&placed);
                let texts = piece.texts.clone();
                let (pw, ph) = (piece.width, piece.height);
                emit_piece_texts(
                    &texts,
                    pw,
                    ph,
                    0.0,
                    0.0,
                    *scale_x,
                    *scale_y,
                    *x,
                    *y,
                    *rotation,
                    affine,
                    rotation_add,
                    *a * alpha,
                    out,
                );
            }
            CollagePrim::Tile { key, cx, cy, width, height, rotation, tile_x, tile_y, alpha: a, .. } => {
                let piece = cache.piece(key);
                if piece.mesh.is_empty() && piece.texts.is_empty() || piece.width <= 0.0 || piece.height <= 0.0 {
                    continue;
                }
                let mesh = piece.mesh.clone();
                let texts = piece.texts.clone();
                let (tw, th) = (piece.width, piece.height);
                let (sin, cos) = rotation.sin_cos();
                // Repeat the tile texture across the region: tile left/top edges march across
                // the region padded by one tile. `tile_x/y` shift the pattern, not the region,
                // exactly like pixi's tilePosition; edges clip imperfectly — v1 approximation.
                let mut x = -width / 2.0 - tw + tile_x.rem_euclid(tw);
                while x < width / 2.0 + tw {
                    let mut y = -height / 2.0 - th + tile_y.rem_euclid(th);
                    while y < height / 2.0 + th {
                        let mut placed = mesh.clone();
                        for vertex in placed.chunks_exact_mut(MESH_STRIDE) {
                            let lx = vertex[0] as f64 + x;
                            let ly = vertex[1] as f64 + y;
                            vertex[0] = (cx + lx * cos - ly * sin) as f32;
                            vertex[1] = (cy + lx * sin + ly * cos) as f32;
                            vertex[5] *= (*a * alpha) as f32;
                        }
                        transform_mesh(&mut placed, affine);
                        out.mesh.extend_from_slice(&placed);
                        emit_piece_texts(
                            &texts,
                            tw,
                            th,
                            x + tw / 2.0,
                            y + th / 2.0,
                            1.0,
                            1.0,
                            *cx,
                            *cy,
                            *rotation,
                            affine,
                            rotation_add,
                            *a * alpha,
                            out,
                        );
                        y += th;
                    }
                    x += tw;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_identity_at_rest() {
        let camera = super::super::timeline::CameraOffset { scale: 1.0, rotation: 0.0, dx: 0.0, dy: 0.0 };
        let m = camera_affine(&camera, 1280.0, 720.0);
        let (x, y) = apply(m, 100.0, 200.0);
        assert!((x - 100.0).abs() < 1e-9 && (y - 200.0).abs() < 1e-9, "rest camera is identity");
    }

    #[test]
    fn camera_scales_about_centre() {
        let camera = super::super::timeline::CameraOffset { scale: 2.0, rotation: 0.0, dx: 0.0, dy: 0.0 };
        let m = camera_affine(&camera, 100.0, 100.0);
        let (x, y) = apply(m, 50.0, 50.0);
        assert!((x - 50.0).abs() < 1e-9, "centre fixed");
        let (x2, _) = apply(m, 100.0, 50.0);
        assert!((x2 - 150.0).abs() < 1e-9, "edge doubles away from centre: {x2}");
    }

    #[test]
    fn tessellate_sticker_nonempty() {
        let paint = collage_shapes::paint_sticker(StickerShape::Heart, 0xffb3d1, None);
        let mesh = tessellate(&paint);
        assert!(mesh.len() > 60, "a heart tessellates to dozens of triangles: {}", mesh.len() / 6);
        assert!(mesh.len() % 6 == 0);
    }

    #[test]
    fn tessellate_film_has_hole_vertices() {
        let paint = collage_shapes::paint_film(0xffb3d1, 54.0);
        let mesh = tessellate(&paint);
        assert!(mesh.len() > 100, "film strip with punched holes tessellates");
    }

    #[test]
    fn collage_cache_reuses() {
        let mut cache = CollageCache::new();
        let key = CollageTexKey::Tape { color: 0xffb3d1, pattern: TapePattern::Stripe };
        let first = cache.piece(&key).mesh.len();
        let second = cache.piece(&key).mesh.len();
        assert_eq!(first, second);
        assert!(first > 0);
    }

    #[test]
    fn polyline_emits_quads() {
        let mut mesh = Vec::new();
        emit_polyline(&mut mesh, super::super::frame::IDENTITY, &[(0.0, 0.0), (100.0, 0.0)], 4.0, [1.0, 1.0, 1.0], 1.0);
        assert!(mesh.len() > 20 * 6, "segments plus caps");
    }

    #[test]
    fn tile_repeats_across_the_whole_region() {
        let mut cache = CollageCache::new();
        let mut out = Emission::default();
        let prim = CollagePrim::Tile {
            front: false,
            key: CollageTexKey::Strip { style: StripStyle::Film, color: 0xffb3d1, thickness: 20 },
            cx: 500.0,
            cy: 100.0,
            width: 400.0,
            height: 20.0,
            rotation: 0.0,
            tile_x: 0.0,
            tile_y: 0.0,
            alpha: 1.0,
        };
        emit_collage(&[prim], super::super::frame::IDENTITY, 0.0, 1.0, &mut cache, &mut out);
        let xs: Vec<f32> = out.mesh.chunks_exact(MESH_STRIDE).map(|vertex| vertex[0]).collect();
        assert!(!xs.is_empty(), "the film tile tessellates");
        assert!(xs.iter().any(|x| *x < 350.0), "the left half is covered");
        assert!(xs.iter().any(|x| *x > 650.0), "the right half is covered");
    }
}
