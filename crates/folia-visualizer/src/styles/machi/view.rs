// machi's iced integration: the logic runtime drives clock/environment/camera/beat state,
// the seeded scene assemblies drive the mesh renderer, and the style registers the same
// shader+canvas-fallback pattern as the other GPU styles. Sign rasterization, atmosphere
// plugs in at the typed hook in the render pass; the depth-tested mesh, lighting and the
// bloom/streak/tilt-shift post chain are live now.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Instant;

use folia_visualizer_core as vcore;
use folia_visualizer_core::core::Rectangle;
use folia_visualizer_core::core::mouse;
use folia_visualizer_core::primitive::CorePrimitive as ShaderPrimitive;

use crate::Scene;

use super::camera::{MachiView, Vec3};
use super::director::BoardTarget;
use super::fx::light_cones::LightCone;
use super::fx::steam::SteamSource;
use super::fx::weather::{FULL_QUALITY_COUNTS, Glint, WeatherLayout, WeatherPalette, sync_weather_colors};
use super::gpu::{GeometryStore, MeshRenderer, PreparedFrame};
use super::gpu_camera::{CameraFrame, look_at_view, orthographic};
use super::gpu_fx::{FxFrameInput, MachiFxGeometry, MachiFxRenderer, PreparedFxFrame};
use super::gpu_light::{LightRig, LocalLight};
use super::gpu_mesh::{MaterialFrame, MeshScene, NodeId, TransformUpdate};
use super::gpu_nobori::{NoboriFrame, NoboriRenderer, NoboriSpec, PreparedNobori};
use super::gpu_panels::{
    PanelBlend, PanelRenderer, PanelSpec, PreparedPanels, grayscale_rgba, ground_matrix, vertical_matrix,
};
use super::gpu_post::{MachiPostChain, PostFrameSettings};
use super::materials::{ColorBlend, GlowLevels, GlowSpec, flatten_palette};
use super::mesh_ir::{Instance, MaterialRef, Node, Primitive as MeshPrimitive};
use super::nobori::{NoboriFace, NoboriSpot, paint_flag, support_group};
use super::paint_ir::{MachiFont, Painter, fit_font, wrap_text};
use super::palette::{MachiPalette, PaletteTheme, resolve_palette};
use super::runtime::{
    BeatInput, FrameInput, MachiRuntime, MachiRuntimeConfig, MachiSceneId, MachiSongContext, RuntimeFrame,
    SceneDefinition, SceneDirection, numeric_seed, theme_key,
};
use super::types::MachiTuning;
use crate::seed_hash::Rng;

/// Texture/raster handoff point. `paint_raster` is being ported in parallel; when it lands
/// the per-scene sign placement tables already carried by the assemblies are rasterized here
/// and submitted as a second instanced-panel layer.
#[derive(Debug, Clone, Default)]
pub struct SignTextureHook {
    pub generation: u64,
}

/// Weather handoff point (`gpu_fx`): rain/snow/drips/steam consume the runtime weather frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct WeatherHook {
    pub rain: f64,
    pub snow: f64,
    pub wetness: f64,
}

pub struct ViewState {
    runtime: RefCell<Option<MachiRuntime>>,
    render_state: Arc<Mutex<SceneRenderState>>,
    clock: RefCell<Instant>,
    song_key: RefCell<u64>,
    owner: Arc<AtomicBool>,
}

impl Default for ViewState {
    fn default() -> Self {
        let owner = Arc::new(AtomicBool::new(true));
        ViewState {
            runtime: RefCell::new(None),
            render_state: Arc::new(Mutex::new(SceneRenderState::with_owner(Arc::clone(&owner)))),
            clock: RefCell::new(Instant::now()),
            song_key: RefCell::new(0),
            owner,
        }
    }
}

pub fn view<'a, Message>(scene: Scene<'a>) -> View<'a, Message> {
    View { scene, _message: std::marker::PhantomData }
}

pub struct View<'a, Message> {
    scene: Scene<'a>,
    _message: std::marker::PhantomData<Message>,
}

fn song_key(seed: &str, lines: &[folia_core::Line]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    seed.hash(&mut hash);
    lines.len().hash(&mut hash);
    for line in lines {
        line.text.hash(&mut hash);
        line.start.to_bits().hash(&mut hash);
        line.end.to_bits().hash(&mut hash);
    }
    hash.finish()
}

fn tuning_values(values: &crate::tuning::Values) -> MachiTuning {
    let read = super::tuning::read(values);
    MachiTuning {
        scene: read.scene,
        time_of_day: read.time_of_day,
        weather: read.weather,
        camera: read.camera,
        motion: read.motion,
        motion_speed: read.motion_speed as f64,
        aperture: read.aperture as f64,
        dof: read.dof as f64,
        dof_range: read.dof_range as f64,
        tilt_shift: read.tilt_shift as f64,
        focus: read.focus,
        focus_offset: read.focus_offset as f64,
        simulated_beat: read.simulated_beat,
        // The custom views are an opaque tuning row (flat manifests cannot
        // type them); without this read the runtime always rested at the
        // default composition and a stored custom view never reached the
        // scene. The legacy singular `view` copies into every scene exactly
        // like normalizeMachiViews.
        views: super::types::machi_views_from_toml(values.opaque("views"), values.opaque("view")),
        ..MachiTuning::default()
    }
}

fn vec3s(points: &[[f64; 3]]) -> Vec<Vec3> {
    points.iter().map(|p| Vec3 { x: p[0], y: p[1], z: p[2] }).collect()
}

fn scene_view(azimuth: f64, elevation: f64, zoom: f64) -> MachiView {
    MachiView { azimuth, elevation, zoom }
}

fn supplemental_environment_art(palette: &MachiPalette) -> Vec<(String, String)> {
    [
        ("skyTopDusk", &palette.sky_top_dusk),
        ("skyBottomDusk", &palette.sky_bottom_dusk),
        ("hemiSkyDusk", &palette.hemi_sky_dusk),
        ("hemiGroundDusk", &palette.hemi_ground_dusk),
        ("moonDusk", &palette.moon_dusk),
        ("skyTopDay", &palette.sky_top_day),
        ("skyBottomDay", &palette.sky_bottom_day),
        ("hemiSkyDay", &palette.hemi_sky_day),
        ("hemiGroundDay", &palette.hemi_ground_day),
        ("moonDay", &palette.moon_day),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_string(), value.clone()))
    .collect()
}

fn instanced(
    primitive: MeshPrimitive,
    material: MaterialRef,
    instances: Vec<Instance>,
    name: &str,
    cast_shadow: bool,
    receive_shadow: bool,
) -> Node {
    Node::Instanced { primitive, material, instances, name: name.to_string(), cast_shadow, receive_shadow }
}

pub struct KowloonAssembly {
    lamp_head: [f64; 3],
    stall_bulb: [f64; 3],
    wok: [f64; 3],
    manhole: [f64; 3],
    signs: Vec<super::kowloon::street::SignPlacement>,
}

enum AssemblyKind {
    Konbini(super::konbini::scene::KonbiniAssembly),
    Station { world: super::station::scene::StationWorld, variation: super::station::seed::StationVariation },
    Kowloon(KowloonAssembly),
}

struct SceneAssembly {
    id: MachiSceneId,
    root: Node,
    art: Vec<(String, String)>,
    glows: Vec<(String, String, f64)>,
    color_keys: Vec<String>,
    framing_points: Vec<Vec3>,
    default_view: MachiView,
    focus_point: [f64; 3],
    puddle_offset: [f64; 2],
    puddle_amount: f64,
    wind_yaw: f64,
    weather_layout: WeatherLayout,
    steam_sources: Vec<SteamSource>,
    light_cones: Vec<LightCone>,
    kind: AssemblyKind,
}

pub fn build_kowloon(seed: &str) -> (Node, KowloonAssembly) {
    use super::kowloon::{bar, blocks, street};
    let street_parts = street::build_street(seed);
    let avoid = street::window_avoid();
    // Upstream: [...street.signBoxes, kowloonScreenFront()], street.footing — the screen
    // front volume keeps cages, ACs and laundry poles off the lyric screen.
    let mut protrusion_signs = street_parts.sign_boxes.clone();
    protrusion_signs.push(street::screen_front());
    let block_parts = blocks::build_blocks(seed, &avoid, &protrusion_signs, &street_parts.footing);
    let bar_parts = bar::build_bar(seed);
    let mut children = Vec::new();
    children.extend(street_parts.nodes.iter().cloned());
    children.extend(block_parts.nodes);
    children.extend(bar_parts.nodes);
    let dark = block_parts.dark;
    children.push(instanced(
        MeshPrimitive::Panel { width: 1.0, height: 1.0 },
        MaterialRef::Toon("windowDark".into()),
        dark,
        "Windows/dark",
        false,
        true,
    ));
    children.push(instanced(
        MeshPrimitive::Panel { width: 1.0, height: 1.0 },
        // Upstream uses a MeshBasicMaterial named machi:glow:windows — the lit
        // windows are self-illuminated and feed the bloom pass.
        MaterialRef::Glow("windows".into()),
        block_parts.lit,
        "Windows/lit",
        false,
        true,
    ));
    children.push(instanced(
        // Upstream instances a unit BoxGeometry scaled per garment — the cloth
        // is 18mm thick, visible edge-on, not a flat plane.
        MeshPrimitive::RoundedBox { width: 1.0, height: 1.0, depth: 1.0, radius: 0.0, segments: 1 },
        MaterialRef::Product,
        block_parts.clothes,
        "Laundry",
        true,
        true,
    ));
    children.push(instanced(
        MeshPrimitive::Cylinder { radius_top: 0.032, radius_bottom: 0.04, height: 1.0, segments: 8 },
        MaterialRef::Product,
        bar_parts.bottles,
        "Bar/bottles",
        false,
        false,
    ));
    (
        Node::group("Kowloon/world", children),
        KowloonAssembly {
            lamp_head: street_parts.lamp_head,
            stall_bulb: street_parts.stall_bulb,
            wok: street_parts.wok,
            manhole: street_parts.manhole,
            signs: street_parts.signs.clone(),
        },
    )
}

fn weather_drips(drips: &[super::mesh_ir::Drip]) -> Vec<super::fx::weather::Drip> {
    drips
        .iter()
        .map(|d| super::fx::weather::Drip { x: d.x, z: d.z, from: d.from, to: d.to, period: d.period, phase: d.phase })
        .collect()
}

fn steam_sources(sources: &[([f64; 3], u32, f64, f64)]) -> Vec<SteamSource> {
    sources
        .iter()
        .map(|(position, puffs, period, size)| SteamSource {
            position: *position,
            puffs: *puffs as usize,
            period: *period,
            size: *size,
        })
        .collect()
}

fn one_cone(apex: [f64; 3], target: [f64; 3], radius: f64) -> Vec<LightCone> {
    vec![LightCone { apex, target, radius, gain: 1.0 }]
}

fn glint(position: [f64; 3], radius: f64) -> Glint {
    Glint { position, radius }
}

fn konbini_nobori_spots() -> Vec<NoboriSpot> {
    super::konbini::scene::NOBORI
        .iter()
        .map(|(x, y, z)| NoboriSpot { x: *x, y: *y, z: *z, rotation_y: super::konbini::scene::NOBORI_ROTATION_Y })
        .collect()
}

fn station_nobori_spots() -> Vec<NoboriSpot> {
    super::station::scene::NOBORI
        .iter()
        .map(|(x, y, z, rotation_y)| NoboriSpot { x: *x, y: *y, z: *z, rotation_y: *rotation_y })
        .collect()
}

fn append_nobori_supports(mut root: Node, spots: &[NoboriSpot]) -> Node {
    if let Node::Group { children, .. } = &mut root {
        children.push(support_group(spots));
    }
    root
}

fn build_traffic_group() -> Node {
    let cars = (0..super::traffic_actor::CAR_COLORS.len())
        .map(|index| {
            let mut car = super::traffic_actor::build_traffic_car(
                &format!("traffic{index}"),
                &format!("Traffic/car{index}"),
                index == super::traffic_actor::TAXI_INDEX,
            );
            if let Node::Group { placement, .. } = &mut car {
                placement.position = [0.0, -100.0, 0.0];
            }
            car
        })
        .collect();
    Node::group("Traffic", cars)
}

fn append_traffic(mut root: Node) -> Node {
    if let Node::Group { children, .. } = &mut root {
        children.push(build_traffic_group());
    }
    root
}

fn door_shadow_needs_redraw(last_drawn: f64, openness: f64) -> bool {
    let settled = openness == 0.0 || openness == 1.0;
    (openness - last_drawn).abs() >= super::konbini::scene::DOOR_SHADOW_STEP || (settled && openness != last_drawn)
}

#[derive(Debug, Clone, Copy, Default)]
struct TrafficNodeIds {
    body: Option<NodeId>,
    wheels: [Option<NodeId>; 4],
}

#[derive(Debug, Clone, Copy)]
struct DoorNode {
    id: NodeId,
    rest_position: [f64; 3],
}

#[derive(Debug, Default)]
struct SceneNodeIds {
    fans: Vec<Option<NodeId>>,
    doors: Vec<DoorNode>,
    traffic: Vec<TrafficNodeIds>,
}

fn compile_scene_node_ids(mesh: &MeshScene, assembly: &SceneAssembly) -> SceneNodeIds {
    let mut ids = SceneNodeIds::default();
    if let AssemblyKind::Konbini(konbini) = &assembly.kind {
        ids.fans = konbini.fans.iter().map(|name| mesh.node_id(name)).collect();
        ids.doors = konbini
            .door_panels
            .iter()
            .filter_map(|info| {
                let name = if info.direction < 0 { "Door/left" } else { "Door/right" };
                let id = mesh.node_id(name)?;
                let Some(Node::Group { placement, .. }) = konbini.world.find(name) else { return None };
                Some(DoorNode { id, rest_position: placement.position })
            })
            .collect();
    }
    ids.traffic = (0..super::traffic_actor::CAR_COLORS.len())
        .map(|index| {
            let body_name = format!("Traffic/car{index}");
            TrafficNodeIds {
                body: mesh.node_id(&body_name),
                wheels: std::array::from_fn(|wheel| mesh.node_id(&format!("{body_name}/wheel{wheel}"))),
            }
        })
        .collect();
    ids
}

fn door_panel_updates(
    doors: &[DoorNode],
    panels: &[super::konbini::store::DoorPanelInfo],
    openness: f64,
) -> Vec<TransformUpdate> {
    let mut updates = Vec::new();
    for (door, info) in doors.iter().zip(panels.iter()) {
        let mut position = door.rest_position;
        position[0] = super::konbini::scene::door_panel_x(info.closed_x, info.direction as f64, openness);
        updates.push(TransformUpdate::position(door.id, position));
    }
    updates
}

fn traffic_updates(
    lanes: &[super::traffic::Lane],
    node_ids: &[TrafficNodeIds],
    road_y: f64,
    time: f64,
    seed: &str,
    chance: f64,
    visible: bool,
) -> Vec<TransformUpdate> {
    let pose = if visible { super::traffic_actor::car_pose(time, seed, lanes, chance) } else { None };
    let mut updates = Vec::new();
    for (index, ids) in node_ids.iter().enumerate() {
        if let (Some(pose), Some(body)) = (pose.filter(|pose| pose.color_index == index), ids.body) {
            updates.push(TransformUpdate {
                node: body,
                position: Some([pose.x, road_y, pose.z]),
                rotation_y: Some(pose.rotation_y),
                ..Default::default()
            });
            for wheel in ids.wheels.iter().flatten() {
                updates.push(TransformUpdate::rotation_z(*wheel, pose.wheel_rotation));
            }
        } else if let Some(body) = ids.body {
            updates.push(TransformUpdate::position(body, [0.0, -100.0, 0.0]));
        }
    }
    updates
}

fn build_scene(id: MachiSceneId, seed: &str, lines: &[folia_core::Line], palette: &MachiPalette) -> SceneAssembly {
    match id {
        MachiSceneId::Konbini => {
            let assembly = super::konbini::scene::build_konbini(lines, seed);
            let root = append_traffic(append_nobori_supports(assembly.world.clone(), &konbini_nobori_spots()));
            let mut art = super::konbini::scene::resolve_konbini_art(seed, &palette.interior_light);
            for (index, color) in super::traffic_actor::CAR_COLORS.iter().enumerate() {
                art.push((format!("traffic{index}"), (*color).to_string()));
            }
            art.push(("white".to_string(), "#ffffff".to_string()));
            art.push(("trafficGlass".to_string(), "#1a2130".to_string()));
            art.push(("trafficRubber".to_string(), "#15171c".to_string()));
            let framing = vec3s(&super::konbini::scene::framing_points());
            SceneAssembly {
                id,
                root,
                color_keys: flatten_palette(palette, &art).into_iter().map(|(key, _)| key).collect(),
                art,
                glows: super::konbini::scene::KONBINI_GLOWS
                    .iter()
                    .map(|(r, k, l)| ((*r).into(), (*k).into(), *l))
                    .collect(),
                framing_points: framing,
                default_view: scene_view(
                    super::konbini::layout::VIEW_AZIMUTH,
                    super::konbini::layout::VIEW_ELEVATION,
                    super::konbini::layout::VIEW_ZOOM,
                ),
                focus_point: super::konbini::scene::focus_point(),
                puddle_offset: [0.0, 0.0],
                puddle_amount: 0.55,
                wind_yaw: 0.2,
                weather_layout: {
                    use super::konbini::layout::LEVEL_LOT;
                    WeatherLayout {
                        half: super::plinth::MACHI_BASE_HALF,
                        ground_y: LEVEL_LOT * 0.5,
                        roofs: assembly
                            .roofs
                            .iter()
                            .map(|r| super::fx::weather::Roof { x0: r.x0, z0: r.z0, x1: r.x1, z1: r.z1, y: r.y })
                            .collect(),
                        drips: weather_drips(&assembly.drips),
                        glints: assembly.rain_glints.iter().map(|(p, r)| glint(*p, *r)).collect(),
                        wind_yaw: assembly.variation.wind_yaw,
                        wind_slant: assembly.variation.wind_slant,
                    }
                },
                steam_sources: steam_sources(&super::konbini::scene::steam_sources()),
                light_cones: one_cone(
                    assembly.street_lamp_head,
                    [
                        assembly.street_lamp_head[0] - 0.2,
                        super::konbini::layout::LEVEL_ROAD,
                        assembly.street_lamp_head[2],
                    ],
                    1.65,
                ),
                kind: AssemblyKind::Konbini(assembly),
            }
        }
        MachiSceneId::Station => {
            let variation = super::station::seed::resolve_variation(
                seed,
                super::station::scene::CAR_COLORS.len() as u32,
                super::station::scene::TAXI_LIVERIES.len() as u32,
            );
            let world = super::station::scene::build_station_world(&variation);
            let root = append_traffic(append_nobori_supports(world.world.clone(), &station_nobori_spots()));
            let mut art: Vec<(String, String)> =
                super::station::scene::resolve_station_art(seed, &palette.brand[2])
                    .into_iter()
                    .map(|(key, value)| (key.to_string(), value))
                    .collect();
            for (index, color) in super::traffic_actor::CAR_COLORS.iter().enumerate() {
                art.push((format!("traffic{index}"), (*color).to_string()));
            }
            art.push(("white".to_string(), "#ffffff".to_string()));
            art.push(("trafficGlass".to_string(), "#1a2130".to_string()));
            art.push(("trafficRubber".to_string(), "#15171c".to_string()));
            let framing = vec3s(&station_framing_points());
            SceneAssembly {
                id,
                root,
                color_keys: flatten_palette(palette, &art).into_iter().map(|(key, _)| key).collect(),
                art,
                glows: super::station::scene::STATION_GLOWS
                    .iter()
                    .map(|(r, k, l)| ((*r).into(), (*k).into(), *l))
                    .collect(),
                framing_points: framing,
                default_view: scene_view(
                    super::station::layout::VIEW_AZIMUTH,
                    super::station::layout::VIEW_ELEVATION,
                    super::station::layout::VIEW_ZOOM,
                ),
                focus_point: super::station::scene::focus_point(),
                puddle_offset: variation.puddle_offset,
                puddle_amount: variation.puddle_amount,
                wind_yaw: variation.wind_yaw,
                weather_layout: WeatherLayout {
                    half: super::plinth::MACHI_BASE_HALF,
                    ground_y: super::station::layout::LEVEL_ROAD,
                    roofs: super::station::scene::station_roofs()
                        .iter()
                        .map(|r| super::fx::weather::Roof { x0: r.x0, z0: r.z0, x1: r.x1, z1: r.z1, y: r.y })
                        .collect(),
                    drips: weather_drips(&super::station::scene::station_drips(seed)),
                    glints: super::station::scene::rain_glints(world.lamp.head, world.motel.glow)
                        .iter()
                        .map(|(p, r)| glint(*p, *r))
                        .collect(),
                    wind_yaw: variation.wind_yaw,
                    wind_slant: variation.wind_slant,
                },
                steam_sources: steam_sources(&super::station::scene::steam_sources(world.truck_exhaust)),
                light_cones: one_cone(
                    world.lamp.head,
                    [world.lamp.head[0] - 0.4, super::station::layout::LEVEL_ROAD, world.lamp.head[2] - 0.6],
                    2.3,
                ),
                kind: AssemblyKind::Station { world, variation },
            }
        }
        MachiSceneId::Kowloon => {
            let (root, meta) = build_kowloon(seed);
            let mut art: Vec<(String, String)> =
                super::kowloon::scene::KOWLOON_ART.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
            for (key, value) in
                super::kowloon::scene::theme_art(&palette.brand[0], &palette.interior_light, &palette.led)
            {
                art.push((key.into(), value));
            }
            art.push(("white".to_string(), "#ffffff".to_string()));
            SceneAssembly {
                id,
                root,
                color_keys: flatten_palette(palette, &art).into_iter().map(|(key, _)| key).collect(),
                art,
                glows: super::kowloon::scene::KOWLOON_GLOWS
                    .iter()
                    .map(|(r, k, l)| ((*r).into(), (*k).into(), *l))
                    .collect(),
                framing_points: vec3s(&super::kowloon::street::framing_points()),
                default_view: scene_view(
                    super::kowloon::layout::VIEW_AZIMUTH,
                    super::kowloon::layout::VIEW_ELEVATION,
                    super::kowloon::layout::VIEW_ZOOM,
                ),
                focus_point: super::kowloon::scene::focus_point(),
                puddle_offset: [0.0, 0.0],
                puddle_amount: 0.68,
                wind_yaw: 0.35,
                weather_layout: WeatherLayout {
                    half: super::plinth::MACHI_BASE_HALF,
                    ground_y: super::kowloon::layout::LEVEL_GROUND,
                    roofs: super::kowloon::scene::kowloon_roofs()
                        .iter()
                        .map(|r| super::fx::weather::Roof { x0: r.x0, z0: r.z0, x1: r.x1, z1: r.z1, y: r.y })
                        .collect(),
                    drips: weather_drips(&super::kowloon::scene::kowloon_drips(seed, &[])),
                    glints: super::kowloon::scene::rain_glints(meta.lamp_head)
                        .iter()
                        .map(|(p, r)| glint(*p, *r))
                        .collect(),
                    wind_yaw: 0.35,
                    wind_slant: 0.13,
                },
                steam_sources: vec![
                    SteamSource { position: meta.manhole, puffs: 7, period: 4.8, size: 1.0 },
                    SteamSource { position: meta.wok, puffs: 5, period: 3.4, size: 0.55 },
                ],
                light_cones: one_cone(meta.lamp_head, super::kowloon::lights::lamp_target(meta.lamp_head), 1.8),
                kind: AssemblyKind::Kowloon(meta),
            }
        }
    }
}

fn station_framing_points() -> Vec<[f64; 3]> {
    use super::plinth::{MACHI_BASE_DEPTH, MACHI_BASE_HALF};
    let h = MACHI_BASE_HALF;
    let mut points = Vec::new();
    for x in [-h, h] {
        for z in [-h, h] {
            points.push([x, 0.0, z]);
            if x < 0.0 || z < 0.0 {
                points.push([x, -MACHI_BASE_DEPTH, z]);
            }
        }
    }
    points.extend([[0.0, 5.2, 0.0], [5.4, 4.8, 1.8], [-5.3, 6.6, 1.8], [0.0, 3.8, -4.8]]);
    points
}

fn catalog_for(
    seed: &str,
    lines: &[folia_core::Line],
    palette: &MachiPalette,
) -> (Vec<SceneDefinition>, [SceneAssembly; 3]) {
    let assemblies = [
        build_scene(MachiSceneId::Konbini, seed, lines, palette),
        build_scene(MachiSceneId::Station, seed, lines, palette),
        build_scene(MachiSceneId::Kowloon, seed, lines, palette),
    ];
    let catalog = assemblies
        .iter()
        .map(|assembly| SceneDefinition {
            id: assembly.id,
            framing_points: assembly.framing_points.clone(),
            default_view: assembly.default_view,
            focus_point: assembly.focus_point,
            reflection_plane_y: 0.02,
            puddle_offset: assembly.puddle_offset,
            puddle_amount: assembly.puddle_amount,
            wind_yaw: assembly.wind_yaw,
            rebuilds_for_seed: true,
            art: assembly.art.clone(),
        })
        .collect();
    (catalog, assemblies)
}

#[derive(Clone)]
struct LyricTexture {
    generation: u64,
    width: u32,
    height: u32,
    rgba: Arc<Vec<u8>>,
}

#[derive(Debug, Clone, Copy)]
struct LedPanelFrame {
    text_scroll: f64,
    used: f64,
    window: f64,
    brightness: f64,
    dots: f64,
    aspect: f64,
}

struct SceneRenderState {
    generation: u64,
    seed: String,
    lyrics_key: u64,
    scene_id: Option<MachiSceneId>,
    assemblies: Option<[SceneAssembly; 3]>,
    mesh: Option<MeshScene>,
    node_ids: SceneNodeIds,
    blend: Option<ColorBlend>,
    glows: GlowLevels,
    light_levels: Vec<(&'static str, f32)>,
    panels: Vec<PanelSpec>,
    nobori: NoboriFrame,
    lyric_screen: super::lyric_screen::LyricScreen,
    lyric_target: Option<(BoardTarget, bool)>,
    lyric_uniforms: Option<super::lyric_screen::ScreenUniforms>,
    lyric_textures: std::collections::HashMap<usize, LyricTexture>,
    led_states: std::collections::HashMap<String, super::led_strip::LedStripState>,
    led_frames: std::collections::HashMap<String, LedPanelFrame>,
    sign_repaint_seen: u64,
    hologram_switch: super::kowloon::hologram::HologramSwitch,
    hologram_key: String,
    hologram_text: Option<super::kowloon::hologram::HologramText>,
    hologram_pending: Option<super::kowloon::hologram::HologramText>,
    hologram_glitch: f32,
    door_shadow_openness: Option<f64>,
    #[allow(dead_code)]
    sign_textures: SignTextureHook,
    paint_owner: Arc<AtomicBool>,
    paint_owner_id: u64,
}

impl Default for SceneRenderState {
    fn default() -> Self {
        SceneRenderState::with_owner(Arc::new(AtomicBool::new(true)))
    }
}

impl SceneRenderState {
    fn with_owner(paint_owner: Arc<AtomicBool>) -> Self {
        static NEXT_PAINT_OWNER: AtomicU64 = AtomicU64::new(1);
        let paint_owner_id = NEXT_PAINT_OWNER.fetch_add(1, Ordering::Relaxed);
        SceneRenderState {
            generation: 0,
            seed: String::new(),
            lyrics_key: 0,
            scene_id: None,
            assemblies: None,
            mesh: None,
            node_ids: SceneNodeIds::default(),
            blend: None,
            glows: GlowLevels::new(),
            light_levels: Vec::new(),
            panels: Vec::new(),
            nobori: NoboriFrame::default(),
            lyric_screen: super::lyric_screen::LyricScreen::new(),
            lyric_target: None,
            lyric_uniforms: None,
            lyric_textures: std::collections::HashMap::new(),
            led_states: std::collections::HashMap::new(),
            led_frames: std::collections::HashMap::new(),
            sign_repaint_seen: 0,
            hologram_switch: super::kowloon::hologram::HologramSwitch::new(),
            hologram_key: String::new(),
            hologram_text: None,
            hologram_pending: None,
            hologram_glitch: 0.0,
            door_shadow_openness: None,
            sign_textures: SignTextureHook::default(),
            paint_owner,
            paint_owner_id,
        }
    }

    fn install_library(&mut self, seed: &str, lyrics_key: u64, assemblies: [SceneAssembly; 3]) {
        self.seed = seed.to_string();
        self.lyrics_key = lyrics_key;
        self.assemblies = Some(assemblies);
        self.scene_id = None;
        self.mesh = None;
        self.node_ids = SceneNodeIds::default();
        self.blend = None;
        self.hologram_key.clear();
        self.hologram_text = None;
        self.hologram_pending = None;
        self.hologram_glitch = 0.0;
        self.hologram_switch = super::kowloon::hologram::HologramSwitch::new();
        self.lyric_screen = super::lyric_screen::LyricScreen::new();
        self.lyric_target = None;
        self.lyric_uniforms = None;
        self.lyric_textures.clear();
        self.led_states.clear();
        self.led_frames.clear();
        self.sign_repaint_seen = 0;
        self.door_shadow_openness = None;
        self.generation += 1;
    }

    fn ensure_scene(&mut self, id: MachiSceneId, palette: &MachiPalette) {
        if self.scene_id == Some(id) && self.mesh.is_some() {
            return;
        }
        let Some(assemblies) = &self.assemblies else { return };
        let assembly =
            assemblies.iter().find(|assembly| assembly.id == id).expect("all three scenes are in the library");
        let mut glows = GlowLevels::new();
        for (role, key, level) in &assembly.glows {
            glows.define(role, key, GlowSpec::at(*level as f32));
        }
        if id != MachiSceneId::Kowloon {
            glows.define("trafficHead", "streetLight", GlowSpec::at(3.2));
            glows.define("trafficTail", "stopRed", GlowSpec::at(2.6));
            glows.define("trafficTaxiLamp", "caution", GlowSpec::at(1.4));
        }
        self.glows = glows;
        let mut art = supplemental_environment_art(palette);
        art.extend(assembly.art.iter().cloned());
        self.blend = Some(ColorBlend::new(palette, &art));
        let mesh = MeshScene::new(assembly.root.clone());
        self.node_ids = compile_scene_node_ids(&mesh, assembly);
        self.mesh = Some(mesh);
        if self.scene_id != Some(id) {
            self.door_shadow_openness = None;
            self.lyric_screen = super::lyric_screen::LyricScreen::new();
            self.lyric_target = None;
            self.lyric_uniforms = None;
            self.lyric_textures.clear();
            self.led_states.clear();
            self.led_frames.clear();
        }
        self.scene_id = Some(id);
        self.generation += 1;
    }

    fn assembly(&self, id: MachiSceneId) -> Option<&SceneAssembly> {
        self.assemblies.as_ref()?.iter().find(|assembly| assembly.id == id)
    }
}

fn rebuild_library_if_needed(state: &mut SceneRenderState, scene: &Scene, palette: &MachiPalette, key: u64) {
    if state.seed == scene.seed && state.lyrics_key == key && state.assemblies.is_some() {
        return;
    }
    let (_, assemblies) = catalog_for(scene.seed, &scene.lyrics.lines, palette);
    state.install_library(scene.seed, key, assemblies);
}

fn sync_runtime(runtime: &mut MachiRuntime, scene: &Scene, tuning: &MachiTuning, now_ms: f64, width: f64, height: f64) {
    runtime.host_resized(width, height);
    let signature = theme_key(scene.theme, "", "", "", "");
    runtime.set_theme(scene.theme.clone(), signature, now_ms);
    runtime.set_tuning(tuning.clone(), now_ms);
    runtime.set_paused(scene.paused);
    runtime.set_static_mode(scene.static_mode);
    runtime.set_show_text(true);
}

fn frame_input<'a>(scene: &Scene<'a>, now_ms: f64, width: f32, height: f32) -> FrameInput<'a> {
    let beat = scene.smart_beat;
    FrameInput {
        now_ms,
        song_time: scene.time,
        audio_power: f64::from(scene.audio.power) / 255.0,
        beat: BeatInput {
            smart_active: beat.beats.is_some() || beat.drums.is_some(),
            ready: true,
            neon_strength: f64::from(beat.machi_neon_pulse_strength),
            ripple_strength: f64::from(beat.machi_drum_ripple_strength),
            flash_strength: f64::from(beat.machi_screen_flash_strength),
            events: beat.beats.unwrap_or(&[]),
            track_scale: 1.0,
            heard_time: Some(beat.heard),
            drum_hits: beat.drums,
            // Upstream beatFx.ts: "the hits are valid at time only while the
            // separation has reached it — past `until` a still-separating
            // track's hits are not known yet" and the effect falls back to
            // its non-drum behaviour rather than going quiet.
            drum_hits_until: beat.drums.and_then(|hits| hits.until),
        },
        gpu_analysis_active: beat.beats.is_some(),
        visible: true,
        screen: super::runtime::ScreenKey {
            width: width.max(1.0) as u32,
            height: height.max(1.0) as u32,
            device_pixel_ratio: 1.0,
            avail_left: 0,
            avail_top: 0,
            frame_rate_cap: 60,
        },
    }
}

fn palette_for(scene: &Scene) -> MachiPalette {
    resolve_palette(&PaletteTheme::from_theme(scene.theme), scene.seed)
}

fn make_runtime(scene: &Scene, tuning: &MachiTuning, width: f64, height: f64) -> MachiRuntime {
    let palette = palette_for(scene);
    let (catalog, _) = catalog_for(scene.seed, &scene.lyrics.lines, &palette);
    let config = MachiRuntimeConfig {
        song: MachiSongContext {
            seed: scene.seed.to_string(),
            lines: scene.lyrics.lines.clone(),
            is_instrumental: scene.lyrics.lines.is_empty(),
            title: scene.title.clone(),
            artist: scene.artist.clone(),
            album: scene.album.clone(),
        },
        theme: scene.theme.clone(),
        theme_signature: theme_key(scene.theme, "", "", "", ""),
        tuning: tuning.clone(),
        width,
        height,
        paused: scene.paused,
        static_mode: scene.static_mode,
        preview_mode: scene.preview,
        transparent: scene.transparent,
        clock_hour: 22.0,
        ..MachiRuntimeConfig::default()
    };
    MachiRuntime::new_ready(config, catalog)
}

fn update_hologram_state(
    state: &mut SceneRenderState,
    runtime: &MachiRuntime,
    direction: &SceneDirection,
    scene_id: MachiSceneId,
) {
    if scene_id != MachiSceneId::Kowloon {
        state.hologram_glitch = 0.0;
        return;
    }
    let song = runtime.song();
    let target = if direction.show_text {
        match direction.target {
            BoardTarget::Line(index) => super::kowloon::hologram::HologramTarget::Line(index),
            BoardTarget::Card => super::kowloon::hologram::HologramTarget::Card,
        }
    } else {
        super::kowloon::hologram::HologramTarget::Card
    };
    let title = if song.title.is_empty() { "KOWLOON" } else { song.title.as_str() };
    let text = super::kowloon::hologram::resolve_hologram_text(target, &song.lines, title, &song.artist);
    let key = format!("{}|{}|machi|700", text.label, text.text);
    if key != state.hologram_key {
        state.hologram_key = key;
        state.hologram_switch.begin(direction.immediate);
        if direction.immediate {
            state.hologram_text = Some(text);
            state.hologram_pending = None;
        } else {
            state.hologram_pending = Some(text);
        }
    }
    let (glitch, paint_pending) = state.hologram_switch.tick(direction.delta, direction.static_mode);
    if paint_pending {
        if let Some(text) = state.hologram_pending.take() {
            state.hologram_text = Some(text);
        }
    }
    state.hologram_glitch = glitch as f32;
}

fn apply_scene_direction(state: &mut SceneRenderState, runtime: &MachiRuntime, frame: &RuntimeFrame) -> bool {
    let id = frame.scene_id;
    state.ensure_scene(
        id,
        &resolve_palette(&PaletteTheme::from_theme(runtime.theme()), &frame.scene.seed),
    );
    let direction = &frame.scene;
    let Some((color_keys, updates, glow_levels, light_levels, door_openness)) =
        state.assembly(id).map(|scene_assembly| {
            let mut door_openness = None;
            let mut updates: Vec<TransformUpdate> = Vec::new();
            let mut glow_levels: Vec<(&'static str, f32)> = Vec::new();
            let mut light_levels: Vec<(&'static str, f32)> = Vec::new();
            match &scene_assembly.kind {
                AssemblyKind::Konbini(konbini) => {
                    let input = super::konbini::scene::FrameInput {
                        song_time: direction.song_time,
                        ambient_time: direction.ambient_time,
                        chorus: direction.chorus,
                        daylight: direction.environment.daylight,
                        street_lamps: direction.look.street_lamps,
                        artificial: direction.look.artificial,
                        beat_warm: direction.beat.warm,
                        beat_thump: direction.beat.thump,
                        beat_neon1: direction.beat.neon_groups[1],
                        flicker: direction.flicker,
                        static_mode: direction.static_mode,
                        instrumental: false,
                        seed: &direction.seed,
                        _marker: std::marker::PhantomData,
                    };
                    let out = super::konbini::scene::direct_frame(konbini, &input);
                    for (fan, angle) in state.node_ids.fans.iter().zip(out.fan_angles.iter()) {
                        if let Some(fan) = fan {
                            updates.push(TransformUpdate::rotation_z(*fan, *angle));
                        }
                    }
                    door_openness = Some(out.door_openness);
                    updates.extend(door_panel_updates(&state.node_ids.doors, &konbini.door_panels, out.door_openness));
                    let lane_pairs = super::konbini::scene::konbini_lanes();
                    let lanes: Vec<super::traffic::Lane> =
                        lane_pairs.chunks(2).map(|pair| super::traffic::Lane { from: pair[0], to: pair[1] }).collect();
                    updates.extend(traffic_updates(
                        &lanes,
                        &state.node_ids.traffic,
                        super::konbini::layout::LEVEL_ROAD,
                        direction.ambient_time,
                        &direction.seed,
                        direction.traffic_chance,
                        !direction.static_mode,
                    ));
                    light_levels.extend([
                        ("interior", out.interior_level as f32),
                        ("street", out.street_level as f32),
                        ("vending", direction.look.artificial as f32),
                        ("pools", out.pools_level as f32),
                    ]);
                    glow_levels.extend([
                        ("ceilingLight", out.interior_level as f32),
                        ("fridgeGlow", out.interior_level as f32),
                        ("vendingGlow", direction.look.artificial as f32),
                        ("lampHead", out.lamp_head_level as f32),
                        ("warmWindow", out.interior_level as f32),
                        ("snackCase", out.interior_level as f32),
                        ("screen", direction.beat.swell_amp.iter().copied().fold(0.0f64, f64::max).max(0.2) as f32),
                        ("redLamp", direction.look.artificial as f32),
                        ("neonRim", out.neon_rim_level as f32),
                    ]);
                }
                AssemblyKind::Station { variation, .. } => {
                    let input = super::station::scene::StationFrameInput {
                        ambient_time: direction.ambient_time,
                        chorus: direction.chorus,
                        flicker: direction.flicker,
                        daylight: direction.environment.daylight,
                        street_lamps: direction.look.street_lamps,
                        artificial: direction.look.artificial,
                        static_mode: direction.static_mode,
                        seed: &direction.seed,
                        hazard_stall: variation.hazard_stall,
                    };
                    let out = super::station::scene::direct_frame(&input, &direction.beat, direction.rain);
                    updates.extend(traffic_updates(
                        &super::station::scene::station_lanes(),
                        &state.node_ids.traffic,
                        super::station::layout::LEVEL_ROAD,
                        direction.ambient_time,
                        &direction.seed,
                        direction.traffic_chance,
                        out.traffic_visible,
                    ));
                    light_levels.extend([
                        ("canopy", out.canopy as f32),
                        ("lamp", out.lamp as f32),
                        ("neon", out.neon as f32),
                        ("screen", out.screen as f32),
                        ("pools", out.pools as f32),
                    ]);
                    glow_levels.extend([
                        ("canopyLight", out.glow_canopy_light as f32),
                        ("pumpScreen", out.screen as f32),
                        ("marker", out.glow_marker as f32),
                        ("carHead", out.glow_car_head as f32),
                        ("carTail", out.glow_car_tail as f32),
                        ("hazard", out.glow_hazard as f32),
                        ("hazardIdle", 0.12),
                        ("vacant", direction.look.artificial as f32),
                        ("lampHead", out.glow_lamp_head as f32),
                        ("motelNeon", out.glow_motel_neon as f32),
                    ]);
                }
                AssemblyKind::Kowloon(_) => {
                    let input = super::kowloon::scene::SceneFrameInput {
                        ambient_time: direction.ambient_time,
                        chorus: direction.chorus,
                        audio: direction.audio,
                        flicker: direction.flicker,
                        daylight: direction.environment.daylight,
                        street_lamps: direction.look.street_lamps,
                        artificial: direction.look.artificial,
                        static_mode: direction.static_mode,
                        seed: &direction.seed,
                    };
                    let levels = super::kowloon::scene::direct_frame(&input, &direction.beat);
                    light_levels.extend([
                        ("bar", levels.bar as f32),
                        ("screen", levels.screen as f32),
                        ("neon", levels.neon as f32),
                        ("holo", levels.holo as f32),
                        ("stall", levels.stall as f32),
                        ("lamp", levels.lamp as f32),
                        ("pools", levels.pools as f32),
                    ]);
                    for (role, level) in super::kowloon::scene::glow_levels(&input, &direction.beat) {
                        glow_levels.push((role, level as f32));
                    }
                }
            }
            (scene_assembly.color_keys.clone(), updates, glow_levels, light_levels, door_openness)
        })
    else {
        return false;
    };
    if let Some(mesh) = state.mesh.as_mut() {
        mesh.apply_transforms(&updates);
    }
    for (role, level) in glow_levels {
        state.glows.set_level(&role, level);
    }
    state.light_levels = light_levels;
    update_hologram_state(state, runtime, direction, frame.scene_id);
    update_sign_motion_state(state, runtime, direction, frame.scene_id);
    state.panels = build_panels(state, runtime, direction);
    state.nobori = build_nobori(state, runtime, direction);
    let mut shadow_redraw = false;
    if let Some(openness) = door_openness {
        let redraw = match state.door_shadow_openness {
            Some(last) => door_shadow_needs_redraw(last, openness),
            // The first depth pass draws the door wherever it already is, so mounting does not
            // need a second redraw just because the watcher was installed.
            None => false,
        };
        if redraw {
            state.door_shadow_openness = Some(openness);
            shadow_redraw = true;
        } else if state.door_shadow_openness.is_none() {
            state.door_shadow_openness = Some(openness);
        }
    }
    if let Some(blend) = state.blend.as_mut() {
        for key in color_keys.iter().map(String::as_str).chain(ENVIRONMENT_KEYS.iter().copied()) {
            blend.set_derived(key, runtime.color(key));
        }
    }
    shadow_redraw
}

const ENVIRONMENT_KEYS: [&str; 5] = ["skyTop", "skyBottom", "hemiSky", "hemiGround", "moon"];

fn level(state: &SceneRenderState, key: &str) -> f32 {
    state.light_levels.iter().find(|(name, _)| *name == key).map(|(_, level)| *level).unwrap_or(1.0)
}

fn light_rig(state: &SceneRenderState, runtime: &MachiRuntime, frame: &RuntimeFrame) -> LightRig {
    let light_position = frame.sky_lights.light_position;
    let length = (light_position[0].powi(2) + light_position[1].powi(2) + light_position[2].powi(2)).sqrt().max(1e-6);
    let mut rig = LightRig {
        hemi_sky: runtime.color("hemiSky"),
        hemi_ground: runtime.color("hemiGround"),
        hemi_intensity: frame.sky_lights.hemi_intensity as f32,
        sun_direction: [
            (light_position[0] / length) as f32,
            (light_position[1] / length) as f32,
            (light_position[2] / length) as f32,
        ],
        sun_color: runtime.color("moon"),
        sun_intensity: frame.sky_lights.sun_intensity as f32,
        wetness: frame.environment.wetness as f32,
        shadow_map_size: frame.sky_lights.shadow_map_size,
        shadow_redraw: frame.sky_lights.shadow_dirty,
        lights: Vec::new(),
    };
    let color = |key: &str| runtime.color(key);
    match frame.scene_id {
        MachiSceneId::Konbini => {
            if let Some(assembly) = state.assembly(frame.scene_id) {
                if let AssemblyKind::Konbini(konbini) = &assembly.kind {
                    let input_levels = super::konbini::lights::LightLevels {
                        interior: f64::from(level(state, "interior")),
                        street: f64::from(level(state, "street")),
                        pools: 1.0,
                    };
                    for light in &konbini.lights {
                        let intensity = super::konbini::lights::light_intensity(light, input_levels) as f32;
                        let position = [light.position[0] as f32, light.position[1] as f32, light.position[2] as f32];
                        let colour = color(light.color_key);
                        if let Some(target) = light.target {
                            rig.lights.push(LocalLight::spot(
                                position,
                                [target[0] as f32, target[1] as f32, target[2] as f32],
                                colour,
                                intensity,
                                light.distance as f32,
                                light.angle as f32,
                                light.penumbra as f32,
                            ));
                        } else {
                            rig.lights.push(LocalLight::point(position, colour, intensity, light.distance as f32));
                        }
                    }
                }
            }
        }
        MachiSceneId::Station => {
            if let Some(assembly) = state.assembly(frame.scene_id) {
                if let AssemblyKind::Station { world, .. } = &assembly.kind {
                    let neon = world.motel.glow;
                    let lamp = world.lamp.head;
                    let levels = super::station::lights::StationLightLevels {
                        canopy: f64::from(level(state, "canopy")),
                        lamp: f64::from(level(state, "lamp")),
                        neon: f64::from(level(state, "neon")),
                        screen: f64::from(level(state, "screen")),
                        pools: 1.0,
                    };
                    for light in super::station::lights::station_lights(lamp, neon) {
                        let intensity = super::station::lights::sync_light_intensity(&light, levels) as f32;
                        let position = [light.position[0] as f32, light.position[1] as f32, light.position[2] as f32];
                        let colour = color(&light.color_key);
                        match light.kind {
                            super::station::lights::StationLightKind::Point => {
                                rig.lights.push(LocalLight::point(position, colour, intensity, light.distance as f32))
                            }
                            super::station::lights::StationLightKind::Spot { angle, penumbra } => {
                                let target = light.target.unwrap_or(light.position);
                                rig.lights.push(LocalLight::spot(
                                    position,
                                    [target[0] as f32, target[1] as f32, target[2] as f32],
                                    colour,
                                    intensity,
                                    light.distance as f32,
                                    angle as f32,
                                    penumbra as f32,
                                ));
                            }
                        }
                    }
                }
            }
        }
        MachiSceneId::Kowloon => {
            if let Some(assembly) = state.assembly(frame.scene_id) {
                if let AssemblyKind::Kowloon(kowloon) = &assembly.kind {
                    let neutral = super::kowloon::lights::LightLevels::default();
                    for light in super::kowloon::lights::point_lights(kowloon.stall_bulb) {
                        rig.lights.push(LocalLight::point(
                            [light.position[0] as f32, light.position[1] as f32, light.position[2] as f32],
                            color(light.key),
                            (light.intensity * f64::from(level(state, light.source))) as f32,
                            light.distance as f32,
                        ));
                    }
                    let head = kowloon.lamp_head;
                    let target = super::kowloon::lights::lamp_target(head);
                    rig.lights.push(LocalLight::spot(
                        [head[0] as f32, head[1] as f32, head[2] as f32],
                        [target[0] as f32, target[1] as f32, target[2] as f32],
                        color("lampCool"),
                        (super::kowloon::lights::LAMP_INTENSITY * neutral.lamp * f64::from(level(state, "lamp")))
                            as f32,
                        super::kowloon::lights::LAMP_RANGE as f32,
                        super::kowloon::lights::LAMP_ANGLE as f32,
                        super::kowloon::lights::LAMP_PENUMBRA as f32,
                    ));
                }
            }
        }
    }
    rig.lights.truncate(super::gpu_light::MAX_LOCAL_LIGHTS);
    rig
}

fn camera_frame(frame: &RuntimeFrame) -> CameraFrame {
    let position = Vec3 { x: frame.camera.position[0], y: frame.camera.position[1], z: frame.camera.position[2] };
    let target = Vec3 { x: frame.camera.target[0], y: frame.camera.target[1], z: frame.camera.target[2] };
    let view = look_at_view(position, target, Vec3 { x: 0.0, y: 1.0, z: 0.0 });
    let zoom = frame.camera.view.zoom.max(1e-6);
    let proj = orthographic(
        -frame.camera.ortho_half_width / zoom,
        frame.camera.ortho_half_width / zoom,
        frame.camera.ortho_bottom / zoom,
        frame.camera.ortho_top / zoom,
        frame.camera.near,
        frame.camera.far,
    );
    CameraFrame {
        view,
        proj,
        view_proj: proj.multiply(&view),
        position: [position.x as f32, position.y as f32, position.z as f32],
        target: [target.x as f32, target.y as f32, target.z as f32],
        half_height: frame.camera.frustum_half_height as f32,
    }
}

fn hash_parts(parts: &[&str]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    for part in parts {
        part.hash(&mut hash);
    }
    hash.finish()
}

fn linear_to_hex(color: [f32; 3]) -> String {
    let channel = |v: f32| {
        let v = v.clamp(0.0, 1.0) as f64;
        let srgb = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        (srgb * 255.0).round().clamp(0.0, 255.0) as u8
    };
    format!("#{:02x}{:02x}{:02x}", channel(color[0]), channel(color[1]), channel(color[2]))
}

fn runtime_hex(runtime: &MachiRuntime, key: &str) -> String {
    linear_to_hex(runtime.color(key))
}

const PAINT_CACHE_BYTES: usize = 32 * 1024 * 1024;

struct PaintEntry {
    generation: u64,
    width: u32,
    height: u32,
    bytes: usize,
    last_used: u64,
    pixels: Arc<Vec<u8>>,
}

struct OwnerPaints {
    owner: Weak<AtomicBool>,
    entries: std::collections::HashMap<String, PaintEntry>,
}

#[derive(Default)]
struct PaintImageCache {
    owners: std::collections::HashMap<u64, OwnerPaints>,
    bytes: usize,
    clock: u64,
}

impl PaintImageCache {
    fn tick(&mut self) -> u64 {
        self.clock = self.clock.wrapping_add(1);
        self.clock
    }

    fn get(&mut self, owner: u64, key: &str, generation: u64, width: u32, height: u32) -> Option<Arc<Vec<u8>>> {
        let tick = self.tick();
        let entry = self.owners.get_mut(&owner)?.entries.get_mut(key)?;
        if entry.generation != generation || entry.width != width || entry.height != height {
            return None;
        }
        entry.last_used = tick;
        Some(Arc::clone(&entry.pixels))
    }

    #[allow(clippy::too_many_arguments)]
    fn insert(
        &mut self,
        owner: u64,
        owner_live: Weak<AtomicBool>,
        key: &str,
        generation: u64,
        width: u32,
        height: u32,
        pixels: Arc<Vec<u8>>,
    ) {
        let bytes = width as usize * height as usize * 4;
        if bytes > PAINT_CACHE_BYTES {
            return;
        }
        let tick = self.tick();
        let owner_entries = self
            .owners
            .entry(owner)
            .or_insert_with(|| OwnerPaints { owner: owner_live, entries: std::collections::HashMap::new() });
        if let Some(old) = owner_entries
            .entries
            .insert(key.to_string(), PaintEntry { generation, width, height, bytes, last_used: tick, pixels })
        {
            self.bytes = self.bytes.saturating_sub(old.bytes);
        }
        self.bytes += bytes;
        self.evict();
    }

    fn evict(&mut self) {
        self.owners.retain(|_, owner| owner.owner.strong_count() > 0 && !owner.entries.is_empty());
        self.bytes = self
            .owners
            .values()
            .flat_map(|owner| owner.entries.values())
            .fold(0usize, |total, entry| total + entry.bytes);
        while self.bytes > PAINT_CACHE_BYTES {
            let mut oldest: Option<(u64, String, u64)> = None;
            for (owner_key, owner) in &self.owners {
                for (key, entry) in &owner.entries {
                    if oldest.as_ref().is_none_or(|(_, _, tick)| entry.last_used < *tick) {
                        oldest = Some((*owner_key, key.clone(), entry.last_used));
                    }
                }
            }
            let Some((owner_key, key, _)) = oldest else { break };
            if let Some(owner) = self.owners.get_mut(&owner_key) {
                if let Some(entry) = owner.entries.remove(&key) {
                    self.bytes = self.bytes.saturating_sub(entry.bytes);
                }
            } else {
                break;
            }
        }
        self.owners.retain(|_, owner| !owner.entries.is_empty());
    }
}

fn paint_cache() -> &'static Mutex<PaintImageCache> {
    static CACHE: std::sync::OnceLock<Mutex<PaintImageCache>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(PaintImageCache::default()))
}

fn cached_paint(
    state: &SceneRenderState,
    key: &str,
    generation: u64,
    width: u32,
    height: u32,
    painter: &Painter,
) -> Arc<Vec<u8>> {
    let owner_key = state.paint_owner_id;
    if let Some(pixels) =
        paint_cache().lock().expect("machi sign cache poisoned").get(owner_key, key, generation, width, height)
    {
        return pixels;
    }
    let pixels = Arc::new(super::paint_raster::paint_painter(painter, width, height));
    paint_cache().lock().expect("machi sign cache poisoned").insert(
        owner_key,
        Arc::downgrade(&state.paint_owner),
        key,
        generation,
        width,
        height,
        Arc::clone(&pixels),
    );
    pixels
}

#[allow(clippy::too_many_arguments)]
fn push_panel(
    panels: &mut Vec<PanelSpec>,
    key: String,
    generation: u64,
    width: u32,
    height: u32,
    rgba: Arc<Vec<u8>>,
    position: [f64; 3],
    rotation_y: f64,
    panel_width: f64,
    panel_height: f64,
    level: f64,
    blend: PanelBlend,
    uv_rect: [f32; 4],
    params: [f32; 4],
) {
    panels.push(PanelSpec {
        key,
        generation,
        width,
        height,
        rgba,
        model: vertical_matrix(position, panel_width, panel_height, rotation_y),
        tint: [level as f32, level as f32, level as f32, 1.0],
        uv_rect,
        params,
        fx: [[0.0; 4]; 6],
        blend,
    });
}

#[allow(clippy::too_many_arguments)]
fn push_painter_panel(
    state: &SceneRenderState,
    panels: &mut Vec<PanelSpec>,
    key: &str,
    generation: u64,
    texture_width: u32,
    texture_height: u32,
    painter: &Painter,
    position: [f64; 3],
    rotation_y: f64,
    panel_width: f64,
    panel_height: f64,
    level: f64,
    blend: PanelBlend,
) {
    let rgba = cached_paint(state, key, generation, texture_width, texture_height, painter);
    push_panel(
        panels,
        key.to_string(),
        generation,
        texture_width,
        texture_height,
        rgba,
        position,
        rotation_y,
        panel_width,
        panel_height,
        level,
        blend,
        [0.0, 0.0, 1.0, 1.0],
        [0.0; 4],
    );
}

fn rgb_hex(color: folia_core::Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b)
}

fn lyric_face_dimensions(state: &SceneRenderState, id: MachiSceneId) -> Option<(f64, f64)> {
    let assembly = state.assembly(id)?;
    match &assembly.kind {
        AssemblyKind::Konbini(konbini) => {
            konbini.board_faces.first().map(|face| (face.width - 0.14, face.height - 0.12))
        }
        AssemblyKind::Station { .. } => {
            let (_, _, _, width, height) = super::station::layout::truck_screen();
            Some((width, height))
        }
        AssemblyKind::Kowloon(_) => Some((super::kowloon::layout::SCREEN.3, super::kowloon::layout::SCREEN.4)),
    }
}

fn lyric_layout(
    runtime: &MachiRuntime,
    target: BoardTarget,
    show_text: bool,
    board: super::board_layout::BoardBox,
    fallback: &str,
) -> (super::board_layout::BoardLayout, bool, String) {
    let song = runtime.song();
    let measure = |text: &str| super::paint_raster::measure_reference(text, 700);
    if let BoardTarget::Line(index) = target {
        if show_text {
            if let Some(line) = song.lines.get(index) {
                return (super::board_layout::layout_board_line(line, board, &measure), false, line.text.clone());
            }
        }
    }
    let title = if song.title.is_empty() { fallback } else { song.title.as_str() };
    let subtitle = if !song.artist.is_empty() { song.artist.as_str() } else { song.album.as_str() };
    let card_title = format!("♪ {title}");
    let layout = super::board_layout::layout_board_card(&card_title, subtitle, board, &measure);
    (layout, true, format!("{card_title}\n{subtitle}"))
}

/// Paint one prepared pool slot in the original's two-half board texture: unsung glyphs on
/// top, sung glyphs below, positioned per glyph from board_layout rather than row-centred text.
fn paint_lyric_slot(
    state: &mut SceneRenderState,
    runtime: &MachiRuntime,
    id: MachiSceneId,
    target: BoardTarget,
    show_text: bool,
    slot: usize,
) {
    let Some((panel_width, panel_height)) = lyric_face_dimensions(state, id) else { return };
    let half = (super::lyric_screen::TEXTURE_WIDTH * panel_height / panel_width.max(1e-6)).round().max(1.0);
    let texture_height = (half * 2.0).round().max(2.0) as u32;
    let board = super::board_layout::BoardBox {
        width: super::lyric_screen::TEXTURE_WIDTH,
        height: half,
        padding_x: 0.05,
        reference_px: super::paint_ir::REFERENCE_PX,
    };
    let fallback = match id {
        MachiSceneId::Konbini => "KONBINI",
        MachiSceneId::Station => "MACHI",
        MachiSceneId::Kowloon => "KOWLOON",
    };
    let (layout, card, content_key) = lyric_layout(runtime, target, show_text, board, fallback);
    let unlit = runtime_hex(runtime, "boardUnlit");
    let lit = runtime_hex(runtime, "boardLit");
    let mut keyword_ranges = Vec::new();
    if !card {
        if let BoardTarget::Line(index) = target {
            if let Some(line) = runtime.song().lines.get(index) {
                keyword_ranges = folia_core::word_color_ranges(&line.text, &runtime.theme().word_colors)
                    .into_iter()
                    .map(|range| super::sign_raster::WordColorRange {
                        start_offset: range.range.start,
                        end_offset: range.range.end,
                        color: rgb_hex(range.color),
                    })
                    .collect();
            }
        }
    }
    let frame = super::sign_raster::resolve_board_paint(
        &layout,
        super::lyric_screen::TEXTURE_WIDTH,
        texture_height as f64,
        &unlit,
        &lit,
        &keyword_ranges,
        card,
    );
    let mut painter = Painter::new();
    for glyph in &frame.glyphs {
        let x = glyph.x * frame.scale_x;
        let y = glyph.center_y * frame.scale_y;
        let px = glyph.font_px * frame.scale_x;
        painter.text(&glyph.text, x, y, px, 700, &glyph.unlit_color, -1.0, 1.0);
        painter.text(&glyph.text, x, y + half, px, 700, &glyph.sung_color, -1.0, 1.0);
    }
    let mut parts = vec![
        content_key,
        unlit,
        lit,
        format!("{panel_width}:{panel_height}:{half}"),
        if card { "card".to_string() } else { "line".to_string() },
    ];
    for range in &keyword_ranges {
        parts.push(format!("{}:{}:{}", range.start_offset, range.end_offset, range.color));
    }
    let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
    let generation = hash_parts(&refs);
    let key = format!("machi-lyric-screen-{slot}");
    let rgba =
        cached_paint(state, &key, generation, super::lyric_screen::TEXTURE_WIDTH as u32, texture_height, &painter);
    state.lyric_screen.commit_layout(slot, layout);
    state.lyric_textures.insert(
        slot,
        LyricTexture { generation, width: super::lyric_screen::TEXTURE_WIDTH as u32, height: texture_height, rgba },
    );
}

fn update_led_strip(
    state: &mut SceneRenderState,
    key: &str,
    text: &str,
    width: f64,
    height: f64,
    dots: f64,
    speed: f64,
    direction: &SceneDirection,
) {
    let aspect = width / height.max(1e-6);
    let measured = super::paint_raster::measure_reference(text, 700);
    let layout = super::sign_raster::layout_led_strip(
        super::led_strip::TEXTURE_WIDTH,
        super::led_strip::TEXTURE_HEIGHT,
        measured,
        super::paint_ir::REFERENCE_PX,
    );
    let strip = state.led_states.entry(key.to_string()).or_insert_with(super::led_strip::LedStripState::new);
    strip.set_text(text, layout.used_width, dots, aspect);
    let scroll = strip.update(direction.delta, speed, direction.static_mode);
    state.led_frames.insert(
        key.to_string(),
        LedPanelFrame {
            text_scroll: scroll,
            used: strip.used(),
            window: strip.window(),
            brightness: super::led_strip::LedStripState::brightness(direction.audio),
            dots,
            aspect,
        },
    );
}

/// Advance the ported lyric-screen and LED-strip state machines once per directed frame. The
/// GPU panels later read only their immutable outputs, mirroring the original scene objects.
fn update_sign_motion_state(
    state: &mut SceneRenderState,
    runtime: &MachiRuntime,
    direction: &SceneDirection,
    id: MachiSceneId,
) {
    let palette = resolve_palette(&PaletteTheme::from_theme(runtime.theme()), &direction.seed);
    let repaint_generation = runtime.sign_repaint_generation();
    if state.sign_repaint_seen != repaint_generation {
        state.sign_repaint_seen = repaint_generation;
        state.lyric_screen.invalidate();
        state.lyric_target = None;
        state.lyric_textures.clear();
        for strip in state.led_states.values_mut() {
            strip.invalidate();
        }
    }

    let target_key = (direction.target, direction.show_text);
    if state.lyric_target != Some(target_key) || direction.target_changed {
        if let Some(slot) = state.lyric_screen.show(direction.target, direction.show_text, direction.immediate) {
            if state.lyric_screen.pool[slot].layout.is_none() {
                paint_lyric_slot(state, runtime, id, direction.target, direction.show_text, slot);
            }
        }
        state.lyric_target = Some(target_key);
    } else if let Some(preheat) = direction.preheat {
        if let Some((slot, repaint)) = state.lyric_screen.preheat(preheat, direction.show_text) {
            if repaint {
                paint_lyric_slot(state, runtime, id, preheat, direction.show_text, slot);
            }
        }
    }
    let uniforms = state.lyric_screen.update(
        direction.song_time,
        direction.delta,
        direction.static_mode,
        direction.chorus,
        direction.audio,
        palette.board_is_light,
    );
    state.lyric_uniforms = Some(uniforms);

    let song = runtime.song();
    // Upstream fallbackTitle is per-scene: konbini passes 'KONBINI', station 'MACHI'
    // (konbiniSigns.ts:244, stationSigns.ts:258); kowloon uses no ticker.
    let fallback = match id {
        MachiSceneId::Konbini => "KONBINI",
        MachiSceneId::Station => "MACHI",
        _ => "MACHI",
    };
    let title = if song.title.is_empty() { fallback.to_string() } else { song.title.clone() };
    let artist = song.artist.clone();
    match id {
        MachiSceneId::Konbini => {
            if let Some(assembly) = state.assembly(id) {
                if let AssemblyKind::Konbini(konbini) = &assembly.kind {
                    if let Some(face) = konbini.fascia_faces.get(1) {
                        let text = super::director::resolve_ticker_text(direction.target, &song.lines, &title, &artist);
                        update_led_strip(
                            state,
                            "konbini-led",
                            &text,
                            face.width,
                            face.height,
                            18.0,
                            1.0 + 0.5 * direction.chorus,
                            direction,
                        );
                    }
                }
            }
        }
        MachiSceneId::Station => {
            if let Some(assembly) = state.assembly(id) {
                if let AssemblyKind::Station { world, .. } = &assembly.kind {
                    let andons: Vec<_> = world.andons.clone();
                    for (index, andon) in andons.iter().enumerate() {
                        let text = match andon.role {
                            super::station::signs::TaxiStripRole::Ticker => {
                                super::director::resolve_ticker_text(direction.target, &song.lines, &title, &artist)
                            }
                            super::station::signs::TaxiStripRole::Credits => {
                                super::station::signs::credits_text(&song.title, &song.artist)
                            }
                        };
                        update_led_strip(
                            state,
                            &format!("station-andon-{index}"),
                            &text,
                            andon.width,
                            andon.height,
                            10.0,
                            super::station::signs::ticker_speed(direction.chorus),
                            direction,
                        );
                    }
                }
            }
        }
        MachiSceneId::Kowloon => {
            let text = super::kowloon::signs::resolve_kowloon_ticker_text(
                direction.target,
                &song.lines,
                &song.title,
                &song.artist,
            );
            update_led_strip(
                state,
                "kowloon-ticker",
                &text,
                super::kowloon::layout::TICKER.3,
                super::kowloon::layout::TICKER.4,
                9.0,
                0.8 + 0.4 * direction.chorus,
                direction,
            );
        }
    }
}

fn theme_icon(runtime: &MachiRuntime) -> String {
    runtime.theme().lyrics_icons.first().cloned().unwrap_or_else(|| "music".to_string())
}

const MACHI_FALLBACK_ICONS: [&str; 4] = ["Store", "Umbrella", "CloudRain", "Moon"];

/// The original icon(index): theme icons modulo their count, or the machi fallback chain
/// modulo its count when the theme has none. drawIcon then still receives the full fallback
/// list so an unresolved theme icon degrades through Store/Umbrella/CloudRain/Moon.
fn theme_icon_at(runtime: &MachiRuntime, index: usize) -> String {
    let icons = &runtime.theme().lyrics_icons;
    if icons.is_empty() {
        MACHI_FALLBACK_ICONS[index % MACHI_FALLBACK_ICONS.len()].to_string()
    } else {
        icons[index % icons.len()].clone()
    }
}

fn push_pool(
    panels: &mut Vec<PanelSpec>,
    key: String,
    gray: Vec<u8>,
    size: u32,
    position: [f64; 3],
    width: f64,
    depth: f64,
    rotation: f64,
    color: [f32; 3],
    brightness: f64,
) {
    panels.push(PanelSpec {
        key,
        generation: 0,
        width: size,
        height: size,
        rgba: Arc::new(grayscale_rgba(&gray)),
        model: ground_matrix(position, width, depth, rotation),
        tint: [color[0] * brightness as f32, color[1] * brightness as f32, color[2] * brightness as f32, 1.0],
        uv_rect: [0.0, 0.0, 1.0, 1.0],
        params: [0.0; 4],
        fx: [[0.0; 4]; 6],
        blend: PanelBlend::Additive,
    });
}

fn build_nobori(state: &SceneRenderState, runtime: &MachiRuntime, direction: &SceneDirection) -> NoboriFrame {
    let mut frame = NoboriFrame {
        flags: Vec::new(),
        time: direction.ambient_time,
        wind: 0.35 + 0.65 * direction.rain.clamp(0.0, 1.0),
    };
    let Some(id) = state.scene_id else { return frame };
    let spots = match id {
        MachiSceneId::Konbini => konbini_nobori_spots(),
        MachiSceneId::Station => station_nobori_spots(),
        MachiSceneId::Kowloon => Vec::new(),
    };
    if spots.is_empty() {
        return frame;
    }
    let song = runtime.song();
    let icon = theme_icon(runtime);
    let brand0 = runtime_hex(runtime, "brand0");
    let brand1 = runtime_hex(runtime, "brand1");
    let brand2 = runtime_hex(runtime, "brand2");
    let sign_text = runtime_hex(runtime, "signText");
    let faces: Vec<(String, String, String, Option<String>)> = match id {
        MachiSceneId::Konbini => {
            let title = if !song.title.is_empty() {
                song.title.clone()
            } else if !song.album.is_empty() {
                song.album.clone()
            } else {
                "町景".to_string()
            };
            let theme = if runtime.theme().name.is_empty() {
                "新発売".to_string()
            } else {
                runtime.theme().name.to_string()
            };
            vec![
                (brand0.clone(), "#ffffff".into(), title, None),
                (brand2.clone(), "#ffffff".into(), theme, Some(icon.clone())),
            ]
        }
        MachiSceneId::Station => vec![
            (brand1.clone(), sign_text.clone(), "セルフ".into(), None),
            (brand2.clone(), sign_text.clone(), "洗車".into(), Some(icon.clone())),
            (brand1.clone(), sign_text.clone(), "灯油".into(), None),
        ],
        MachiSceneId::Kowloon => Vec::new(),
    };
    let font = MachiFont { weight: 700 };
    let measure = |text: &str| super::paint_raster::measure_reference(text, font.weight);
    for (index, spot) in spots.iter().enumerate() {
        let Some((background, ink, text, icon)) = faces.get(index % faces.len()) else { continue };
        let face = NoboriFace { background, ink, text, icon: icon.as_deref() };
        let painter = paint_flag(128.0, 416.0, &face, font, &measure);
        let generation = hash_parts(&[id.as_str(), background, ink, text, icon.as_deref().unwrap_or("")]);
        let key = format!("nobori-{}-{index}", id.as_str());
        frame.flags.push(NoboriSpec {
            key: key.clone(),
            generation,
            width: 128,
            height: 416,
            rgba: cached_paint(state, &key, generation, 128, 416, &painter),
            position: [spot.x, spot.y, spot.z],
            rotation_y: spot.rotation_y,
            phase: index as f64 * 1.9,
        });
    }
    frame
}

fn append_traffic_pool(
    panels: &mut Vec<PanelSpec>,
    state: &SceneRenderState,
    runtime: &MachiRuntime,
    direction: &SceneDirection,
) {
    if direction.static_mode {
        return;
    }
    let Some(id) = state.scene_id else { return };
    let seed = direction.seed.as_str();
    let (lanes, road_y) = match id {
        MachiSceneId::Konbini => (
            super::konbini::scene::konbini_lanes()
                .chunks(2)
                .map(|pair| super::traffic::Lane { from: pair[0], to: pair[1] })
                .collect::<Vec<_>>(),
            super::konbini::layout::LEVEL_ROAD,
        ),
        MachiSceneId::Station => (super::station::scene::station_lanes().to_vec(), super::station::layout::LEVEL_ROAD),
        MachiSceneId::Kowloon => return,
    };
    let Some(pose) = super::traffic_actor::car_pose(direction.ambient_time, seed, &lanes, direction.traffic_chance)
    else {
        return;
    };
    let center = [pose.x + pose.rotation_y.cos() * 3.4, road_y + 0.008, pose.z - pose.rotation_y.sin() * 3.4];
    let (shadow_width, shadow_height, shadow_rgba) = super::traffic_actor::soft_ellipse_texture(false);
    panels.push(PanelSpec {
        key: "traffic-car-shadow".into(),
        generation: 0,
        width: shadow_width as u32,
        height: shadow_height as u32,
        rgba: Arc::new(shadow_rgba),
        model: ground_matrix([pose.x, road_y + 0.004, pose.z], 3.7, 1.9, pose.rotation_y),
        tint: [0.0, 0.0, 0.0, 0.55],
        uv_rect: [0.0, 0.0, 1.0, 1.0],
        params: [0.0; 4],
        fx: [[0.0; 4]; 6],
        blend: PanelBlend::Normal,
    });
    let (width, height, rgba) = super::traffic_actor::soft_ellipse_texture(true);
    let light = runtime.color("streetLight");
    panels.push(PanelSpec {
        key: "traffic-headlight-pool".into(),
        generation: 0,
        width: width as u32,
        height: height as u32,
        rgba: Arc::new(rgba),
        model: ground_matrix(center, 3.6, 2.4, pose.rotation_y),
        tint: [light[0] * 0.3, light[1] * 0.3, light[2] * 0.3, 1.0],
        uv_rect: [0.0, 0.0, 1.0, 1.0],
        params: [0.0; 4],
        fx: [[0.0; 4]; 6],
        blend: PanelBlend::Additive,
    });
}

fn build_panels(state: &SceneRenderState, runtime: &MachiRuntime, direction: &SceneDirection) -> Vec<PanelSpec> {
    let mut panels = Vec::new();
    let Some(id) = state.scene_id else { return panels };
    let Some(assembly) = state.assembly(id) else { return panels };

    // Shared sign-painting inputs. Colours round-trip through the runtime's linear blend into
    // the sRGB hex strings the Canvas-IR painters expect; rasterization itself is cached by
    // content generation, so only actual text/theme changes repaint pixels.
    let song = runtime.song().clone();
    let font = MachiFont { weight: 700 };
    let measure = |text: &str| super::paint_raster::measure_reference(text, font.weight);
    let icon0 = theme_icon_at(runtime, 0);
    let icon1 = theme_icon_at(runtime, 1);
    let icon2 = theme_icon_at(runtime, 2);
    let icon_fallbacks = &MACHI_FALLBACK_ICONS;
    let brand0 = runtime_hex(runtime, "brand0");
    let brand1 = runtime_hex(runtime, "brand1");
    let brand2 = runtime_hex(runtime, "brand2");
    let brand = [brand0.as_str(), brand1.as_str(), brand2.as_str()];
    let sign_base = runtime_hex(runtime, "signBase");
    let sign_text = runtime_hex(runtime, "signText");
    let neon = runtime_hex(runtime, "neon");
    let title = if song.title.is_empty() { id.as_str().to_uppercase() } else { song.title.clone() };
    let artist = song.artist.clone();
    let palette = resolve_palette(&PaletteTheme::from_theme(runtime.theme()), &direction.seed);
    let push_lyric = |panels: &mut Vec<PanelSpec>, position: [f64; 3], rotation_y: f64, width: f64, height: f64| {
        let Some(uniforms) = state.lyric_uniforms.as_ref() else { return };
        let Some(slot) = uniforms.slot_index else { return };
        let Some(texture) = state.lyric_textures.get(&slot) else { return };
        let before = panels.len();
        push_panel(
            panels,
            format!("machi-lyric-screen-{slot}"),
            texture.generation,
            texture.width,
            texture.height,
            texture.rgba.clone(),
            position,
            rotation_y,
            width,
            height,
            1.0,
            PanelBlend::Normal,
            [0.0, 0.0, 1.0, 1.0],
            [2.0, direction.ambient_time as f32, uniforms.glitch as f32, 0.004],
        );
        let base_scale = if palette.board_is_light { 0.98 } else { 1.0 };
        let base = runtime.color("boardBase");
        let moon = runtime.color("moon");
        let cells_x = super::lyric_screen::CELLS_X as f32;
        let cells_y = (cells_x * height as f32 / width.max(1e-6) as f32).round().max(1.0);
        let spec = &mut panels[before];
        spec.tint = [moon[0] * 0.35, moon[1] * 0.35, moon[2] * 0.35, 1.0];
        spec.fx = [
            [uniforms.row_bottom[0] as f32, uniforms.row_bottom[1] as f32, uniforms.row_bottom[2] as f32, cells_x],
            [uniforms.reveal[0] as f32, uniforms.reveal[1] as f32, uniforms.reveal[2] as f32, cells_y],
            [uniforms.lit_gain as f32, uniforms.unlit_gain as f32, uniforms.bright as f32, uniforms.peak as f32],
            [base[0] * base_scale, base[1] * base_scale, base[2] * base_scale, 0.0],
            direction.beat.swell_at.map(|v| v as f32),
            direction.beat.swell_amp.map(|v| v as f32),
        ];
    };
    let push_led = |panels: &mut Vec<PanelSpec>,
                    key: &str,
                    text: &str,
                    position: [f64; 3],
                    rotation_y: f64,
                    width: f64,
                    height: f64,
                    _speed: f64,
                    _brightness: f64| {
        let Some(frame) = state.led_frames.get(key) else { return };
        let measured = super::paint_raster::measure_reference(text, 700);
        let layout = super::sign_raster::layout_led_strip(
            super::led_strip::TEXTURE_WIDTH,
            super::led_strip::TEXTURE_HEIGHT,
            measured,
            super::paint_ir::REFERENCE_PX,
        );
        let mut painter = Painter::new();
        painter.fill_rect(0.0, 0.0, super::led_strip::TEXTURE_WIDTH, super::led_strip::TEXTURE_HEIGHT, "#000000");
        painter.text(text, layout.text_x, layout.text_y, layout.font_px, 700, "#ffffff", -1.0, 1.0);
        let generation = hash_parts(&[text, "led-dot-matrix"]);
        let rgba = cached_paint(
            state,
            key,
            generation,
            super::led_strip::TEXTURE_WIDTH as u32,
            super::led_strip::TEXTURE_HEIGHT as u32,
            &painter,
        );
        let before = panels.len();
        push_panel(
            panels,
            key.to_string(),
            generation,
            super::led_strip::TEXTURE_WIDTH as u32,
            super::led_strip::TEXTURE_HEIGHT as u32,
            rgba,
            position,
            rotation_y,
            width,
            height,
            1.0,
            PanelBlend::Normal,
            [0.0, 0.0, 1.0, 1.0],
            [1.0, frame.text_scroll as f32, frame.used as f32, frame.window as f32],
        );
        let tint = runtime.color("led");
        let spec = &mut panels[before];
        spec.tint = [tint[0], tint[1], tint[2], 1.0];
        spec.fx[0] = [frame.dots as f32, frame.aspect as f32, frame.brightness as f32, 0.0];
    };
    match &assembly.kind {
        AssemblyKind::Konbini(konbini) => {
            // Fascia lightbox and right-side LED strip.
            if let Some(face) = konbini.fascia_faces.first() {
                let height = (1200.0 * face.height / face.width).round().max(1.0) as u32;
                let input = super::konbini::sign_paint::FasciaPaint {
                    font,
                    title: &title,
                    icon: &icon0,
                    fallbacks: icon_fallbacks,
                    base: &sign_base,
                    text: &sign_text,
                    brand,
                };
                let painter = super::konbini::sign_paint::paint_fascia(1200.0, height as f64, &input, &measure);
                let generation = hash_parts(&[&title, &icon0, &sign_base, &sign_text, &brand0, &brand1, &brand2]);
                let lift = 1.0 + 0.08 * direction.chorus + 0.05 * direction.audio;
                push_painter_panel(
                    state,
                    &mut panels,
                    "konbini-fascia",
                    generation,
                    1200,
                    height,
                    &painter,
                    face.position,
                    face.rotation_y,
                    face.width,
                    face.height,
                    0.78 * lift,
                    PanelBlend::Normal,
                );
            }
            if let Some(face) = konbini.fascia_faces.get(1) {
                let ticker = super::director::resolve_ticker_text(direction.target, &song.lines, &title, &artist);
                push_led(
                    &mut panels,
                    "konbini-led",
                    &ticker,
                    face.position,
                    face.rotation_y,
                    face.width,
                    face.height,
                    1.0 + 0.5 * direction.chorus,
                    0.9 + 0.2 * direction.audio,
                );
            }
            // Pylon lightbox, both faces sharing one texture.
            if let Some(first) = konbini.pylon_faces.first() {
                let height = (384.0 * first.height / first.width).round().max(1.0) as u32;
                let input = super::konbini::sign_paint::PylonPaint {
                    font,
                    icon: &icon0,
                    fallbacks: icon_fallbacks,
                    base: &sign_base,
                    brand,
                };
                let painter = super::konbini::sign_paint::paint_pylon(384.0, height as f64, &input, &measure);
                let generation = hash_parts(&[&icon0, &sign_base, &brand0, &brand1, &brand2]);
                for face in &konbini.pylon_faces {
                    push_painter_panel(
                        state,
                        &mut panels,
                        "konbini-pylon",
                        generation,
                        384,
                        height,
                        &painter,
                        face.position,
                        face.rotation_y,
                        face.width,
                        face.height,
                        0.95,
                        PanelBlend::Normal,
                    );
                }
            }
            // Window posters, neon icon, A-frame chalkboard.
            for (index, (heading, body, bg, ink, accent, tag, x)) in [
                (
                    if artist.is_empty() { title.clone() } else { artist.clone() },
                    if song.album.is_empty() { "NOW ON SALE".to_string() } else { song.album.clone() },
                    brand1.clone(),
                    brand0.clone(),
                    brand2.clone(),
                    "NEW",
                    -4.05,
                ),
                (
                    if runtime.theme().name.is_empty() {
                        if song.album.is_empty() { title.clone() } else { song.album.clone() }
                    } else {
                        runtime.theme().name.to_string()
                    },
                    "LIMITED".to_string(),
                    brand2.clone(),
                    "#ffffff".to_string(),
                    brand0.clone(),
                    "限定",
                    -3.33,
                ),
            ]
            .iter()
            .enumerate()
            {
                let input = super::konbini::sign_paint::PosterPaint {
                    font,
                    heading,
                    body,
                    icon: if index == 0 { &icon1 } else { &icon2 },
                    fallbacks: icon_fallbacks,
                    background: bg,
                    ink,
                    accent,
                    tag,
                };
                let painter = super::konbini::sign_paint::paint_poster(256.0, 364.0, &input, &measure);
                let generation =
                    hash_parts(&[heading, body, bg, ink, accent, tag, if index == 0 { &icon1 } else { &icon2 }]);
                push_painter_panel(
                    state,
                    &mut panels,
                    &format!("konbini-poster{index}"),
                    generation,
                    256,
                    364,
                    &painter,
                    [*x, 1.62, super::konbini::layout::store::Z1 - 0.075],
                    0.0,
                    0.56,
                    0.8,
                    0.95,
                    PanelBlend::Normal,
                );
            }
            let painter = super::konbini::sign_paint::paint_neon(256.0, 256.0, &icon0, icon_fallbacks, &neon);
            let generation = hash_parts(&[&icon0, &neon]);
            let pulse = if direction.static_mode {
                1.0
            } else {
                0.85 + 0.15 * (direction.ambient_time * 2.2).sin() + 0.4 * direction.chorus
            };
            push_painter_panel(
                state,
                &mut panels,
                "konbini-neon",
                generation,
                256,
                256,
                &painter,
                [super::konbini::layout::store::X1 - 0.1, 1.55, -1.95],
                std::f64::consts::FRAC_PI_2,
                0.86,
                0.86,
                1.6 * pulse,
                PanelBlend::Additive,
            );
            if let Some(face) = konbini.a_frame_faces.first() {
                let theme_name = runtime.theme().name.as_ref();
                let note = if theme_name.is_empty() {
                    artist.clone()
                } else {
                    runtime.theme().description.clone().unwrap_or_default()
                };
                let input = super::konbini::sign_paint::AFramePaint {
                    font,
                    heading: "本日のテーマ",
                    title: if theme_name.is_empty() { &title } else { theme_name },
                    note: &note,
                    icon: &icon1,
                    fallbacks: icon_fallbacks,
                    chalk: "#eef1ea",
                    accent: &brand0,
                };
                let height = (256.0 * face.height / face.width).round().max(1.0) as u32;
                let painter = super::konbini::sign_paint::paint_a_frame(256.0, height as f64, &input, &measure);
                let generation = hash_parts(&[&title, &note, &icon1, &brand0, theme_name]);
                push_painter_panel(
                    state,
                    &mut panels,
                    "konbini-aframe",
                    generation,
                    256,
                    height,
                    &painter,
                    face.position,
                    face.rotation_y,
                    face.width,
                    face.height,
                    1.0,
                    PanelBlend::Normal,
                );
            }
            // The triangular rooftop lyric board: one shared two-state texture on three faces.
            for face in &konbini.board_faces {
                push_lyric(&mut panels, face.position, face.rotation_y, face.width - 0.14, face.height - 0.12);
            }
            let levels = super::konbini::lights::LightLevels {
                interior: f64::from(level(state, "interior")),
                street: f64::from(level(state, "street")),
                pools: f64::from(level(state, "pools")),
            };
            for (pool_index, pool) in konbini.pools.iter().enumerate() {
                let brightness = super::konbini::lights::pool_scale(pool, levels);
                if brightness > 0.002 {
                    push_pool(
                        &mut panels,
                        format!("konbini-pool-{}-{}", pool.round, pool_index),
                        super::konbini::lights::pool_texture(96, pool.round),
                        96,
                        pool.position,
                        pool.size[0],
                        pool.size[1],
                        pool.rotation_y,
                        runtime.color(pool.color_key),
                        brightness,
                    );
                }
            }
        }
        AssemblyKind::Station { world, .. } => {
            // Station canopy fascia.
            let canopy_name = if !artist.is_empty() {
                artist.clone()
            } else if !song.album.is_empty() {
                song.album.clone()
            } else {
                title.clone()
            }
            .to_uppercase();
            let canopy_input = super::station::sign_paint::CanopyPaintInput {
                font,
                name: &canopy_name,
                icon: &icon0,
                fallbacks: icon_fallbacks,
                base: &sign_base,
                text: &sign_text,
                brand,
            };
            let canopy_painter =
                super::station::sign_paint::paint_station_canopy(1024.0, 152.0, &canopy_input, &measure);
            let canopy_generation =
                hash_parts(&[&canopy_name, &icon0, &sign_base, &sign_text, &brand0, &brand1, &brand2]);
            for face in [&world.canopy.sign_front, &world.canopy.sign_right] {
                push_painter_panel(
                    state,
                    &mut panels,
                    "station-canopy",
                    canopy_generation,
                    1024,
                    152,
                    &canopy_painter,
                    face.position,
                    face.rotation_y,
                    face.width,
                    face.height,
                    0.82,
                    PanelBlend::Normal,
                );
            }
            // Pylon rows: playback clock, song length, lyric number.
            let clock = |time: f64| {
                format!("{}:{:02}", (time.max(0.0) / 60.0).floor() as u32, (time.max(0.0) % 60.0).floor() as u32)
            };
            let total = song.lines.iter().map(|line| line.end).fold(0.0f64, f64::max);
            let line_no = match direction.target {
                BoardTarget::Line(index) => index + 1,
                BoardTarget::Card => 0,
            };
            let row0 = clock(direction.song_time);
            let row1 = clock(total);
            let row2 = format!("{:02}", line_no);
            let rows = [
                super::station::sign_paint::PylonRow { label: "TIME", digits: &row0 },
                super::station::sign_paint::PylonRow { label: "LENGTH", digits: &row1 },
                super::station::sign_paint::PylonRow { label: "LYRIC", digits: &row2 },
            ];
            let pylon_input = super::station::sign_paint::PylonPaintInput {
                font,
                icon: &icon0,
                fallbacks: icon_fallbacks,
                brand,
                rows: &rows,
                digit: "#ff5a3c",
            };
            let pylon_painter = super::station::sign_paint::paint_station_pylon(360.0, 620.0, &pylon_input, &measure);
            let pylon_generation = hash_parts(&[&row0, &row1, &row2, &icon0, &brand0, &brand1, &brand2]);
            for face in &world.pylon.faces {
                push_painter_panel(
                    state,
                    &mut panels,
                    "station-pylon",
                    pylon_generation,
                    360,
                    620,
                    &pylon_painter,
                    face.position,
                    face.rotation_y,
                    face.width,
                    face.height,
                    0.92,
                    PanelBlend::Normal,
                );
            }
            // Motel neon sign stack.
            let tall = super::station::sign_paint::paint_motel_tall(256.0, 760.0, &neon);
            let name = super::station::sign_paint::paint_motel_name(640.0, 190.0, &title, &neon, &measure);
            let vacancy_full = direction.chorus > 0.5;
            let vacancy = super::station::sign_paint::paint_motel_vacancy(384.0, 150.0, vacancy_full);
            let neon_generation = hash_parts(&[&title, &neon, if vacancy_full { "full" } else { "vacant" }]);
            let sign_level = 1.1 * direction.look.artificial.max(0.15);
            push_painter_panel(
                state,
                &mut panels,
                "station-motel-tall",
                neon_generation,
                256,
                760,
                &tall,
                world.motel.tall.position,
                world.motel.tall.rotation_y,
                world.motel.tall.width,
                world.motel.tall.height,
                sign_level,
                PanelBlend::Normal,
            );
            push_painter_panel(
                state,
                &mut panels,
                "station-motel-name",
                neon_generation,
                640,
                190,
                &name,
                world.motel.name.position,
                world.motel.name.rotation_y,
                world.motel.name.width,
                world.motel.name.height,
                sign_level,
                PanelBlend::Normal,
            );
            push_painter_panel(
                state,
                &mut panels,
                "station-motel-vacancy",
                neon_generation,
                384,
                150,
                &vacancy,
                world.motel.vacancy.position,
                world.motel.vacancy.rotation_y,
                world.motel.vacancy.width,
                world.motel.vacancy.height,
                sign_level,
                PanelBlend::Normal,
            );
            // The truck's ad face carries the lyric screen.
            let (x, y, z, width, height) = super::station::layout::truck_screen();
            push_lyric(&mut panels, [x, y, z], 0.0, width, height);
            // Taxi roof lights are the same looping LED strip engine as the fascia ticker:
            // the leading strip follows the lyric target, trailing strips roll credits.
            for (index, andon) in world.andons.iter().enumerate() {
                let text = match andon.role {
                    super::station::signs::TaxiStripRole::Ticker => {
                        super::director::resolve_ticker_text(direction.target, &song.lines, &title, &artist)
                    }
                    super::station::signs::TaxiStripRole::Credits => {
                        super::station::signs::credits_text(&song.title, &song.artist)
                    }
                };
                push_led(
                    &mut panels,
                    &format!("station-andon-{index}"),
                    &text,
                    andon.position,
                    andon.rotation_y,
                    andon.width,
                    andon.height,
                    super::station::signs::ticker_speed(direction.chorus),
                    1.0,
                );
            }
            let levels = super::station::lights::StationLightLevels {
                canopy: f64::from(level(state, "canopy")),
                lamp: f64::from(level(state, "lamp")),
                neon: f64::from(level(state, "neon")),
                screen: f64::from(level(state, "screen")),
                pools: f64::from(level(state, "pools")),
            };
            let (_, _, rgba) = super::station::lights::light_pool_texture();
            for (pool_index, pool) in super::station::lights::light_pools(world.lamp.head).into_iter().enumerate() {
                let brightness = super::station::lights::pool_brightness(&pool, levels);
                if brightness > 0.002 {
                    push_pool(
                        &mut panels,
                        format!("station-pool-{}", pool_index),
                        rgba.clone(),
                        128,
                        pool.position,
                        pool.width,
                        pool.depth,
                        0.0,
                        runtime.color(&pool.color_key),
                        brightness,
                    );
                }
            }
        }
        AssemblyKind::Kowloon(kowloon) => {
            use super::kowloon::layout::{BAR_SIGN, SCREEN, TICKER};
            // Seeded hanging-sign atlas. One texture is shared by every panel; each face
            // samples only its packed rectangle and is modulated by its electrical slot.
            let bar_sign = super::kowloon::street::SignPlacement {
                position: [BAR_SIGN.0, BAR_SIGN.1, BAR_SIGN.2 + 0.004],
                rotation_y: 0.0,
                width: BAR_SIGN.3,
                height: BAR_SIGN.4,
                vertical: false,
                role: "shop",
            };
            let plan = super::kowloon::signs::build_atlas_plan(&direction.seed, bar_sign, &kowloon.signs);
            let content = super::kowloon::signs::KowloonSignContent {
                title: title.clone(),
                artist: artist.clone(),
                album: song.album.clone(),
                neon: neon.clone(),
                brand0: brand0.clone(),
                board_is_light: false,
                font_stack: "machi".to_string(),
                font,
            };
            let painters = super::kowloon::signs::paint_atlas(&plan, &content, &measure);
            let mut atlas_painter = Painter::new();
            for painter in &painters {
                atlas_painter.ops.extend(painter.ops.iter().cloned());
            }
            let atlas_height = plan.height.round().max(1.0) as u32;
            let atlas_generation = hash_parts(&[&direction.seed, &title, &artist, &song.album, &neon, &brand0]);
            let atlas_rgba = cached_paint(state, "kowloon-atlas", atlas_generation, 2048, atlas_height, &atlas_painter);
            let electrical = super::kowloon::signs::kowloon_neon_levels(
                direction.look.artificial,
                direction.chorus,
                direction.flicker,
                direction.ambient_time,
                direction.static_mode,
                &direction.seed,
            );
            let slot_levels = super::kowloon::signs::atlas_slot_levels(electrical, &direction.beat);
            for entry in &plan.entries {
                let uv = [
                    (entry.rect.x / plan.width) as f32,
                    (entry.rect.y / plan.height) as f32,
                    (entry.rect.width / plan.width) as f32,
                    (entry.rect.height / plan.height) as f32,
                ];
                push_panel(
                    &mut panels,
                    "kowloon-atlas".to_string(),
                    atlas_generation,
                    2048,
                    atlas_height,
                    atlas_rgba.clone(),
                    entry.placement.position,
                    entry.placement.rotation_y,
                    entry.placement.width,
                    entry.placement.height,
                    (1.1 + 0.55 * slot_levels[entry.slot]).max(0.0),
                    PanelBlend::Normal,
                    uv,
                    [0.0; 4],
                );
            }
            // Lyric screen and scrolling ticker underneath it.
            push_lyric(&mut panels, [SCREEN.0, SCREEN.1, SCREEN.2 + 0.006], 0.0, SCREEN.3, SCREEN.4);
            let ticker =
                super::kowloon::signs::resolve_kowloon_ticker_text(direction.target, &song.lines, &title, &artist);
            push_led(
                &mut panels,
                "kowloon-ticker",
                &ticker,
                [TICKER.0, TICKER.1, TICKER.2 + 0.006],
                0.0,
                TICKER.3,
                TICKER.4,
                1.0 + 0.5 * direction.chorus,
                0.9 + 0.2 * direction.audio,
            );
            // Floating next-line hologram. The texture carries only white text; panel shader
            // mode 3 reproduces the original scanlines, sweep, frame, flicker and tear glitch.
            use super::kowloon::layout::HOLOGRAM;
            let holo_text = state.hologram_text.clone().unwrap_or_else(|| super::kowloon::hologram::HologramText {
                label: String::new(),
                text: String::new(),
            });
            let mut holo_painter = Painter::new();
            let max_width = 1024.0 * 0.88;
            let mut text_px = 376.0 * 0.3;
            let mut rows = wrap_text(&measure, &holo_text.text, max_width, 2, text_px);
            if rows.len() > 1 {
                text_px = 376.0 * 0.28;
                rows = wrap_text(&measure, &holo_text.text, max_width, 2, text_px);
            }
            let layout = super::kowloon::hologram::paint_layout(rows.len());
            if !holo_text.label.is_empty() {
                holo_painter.text(
                    &format!("▸ {}", holo_text.label),
                    layout.label_x,
                    layout.label_y,
                    layout.label_px,
                    700,
                    "#ffffff",
                    -1.0,
                    0.75,
                );
            }
            for (row_index, row) in rows.iter().enumerate() {
                let px = if rows.len() == 1 { fit_font(&measure, row, max_width, text_px, 24.0) } else { text_px };
                holo_painter.text(
                    row,
                    512.0,
                    super::kowloon::hologram::row_y(&layout, row_index, rows.len()),
                    px,
                    700,
                    "#ffffff",
                    0.0,
                    1.0,
                );
            }
            let holo_generation = hash_parts(&[&holo_text.label, &holo_text.text]);
            let holo_rgba = cached_paint(state, "kowloon-hologram", holo_generation, 1024, 376, &holo_painter);
            let holo_level = (0.3 + 0.7 * (1.0 - direction.environment.daylight))
                * (0.9 + 0.1 * direction.flicker)
                * (1.0 + 0.15 * direction.chorus);
            let holo_color = runtime.color("holo");
            let holo_time = if direction.static_mode { 0.0 } else { direction.ambient_time };
            panels.push(PanelSpec {
                key: "kowloon-hologram".to_string(),
                generation: holo_generation,
                width: 1024,
                height: 376,
                rgba: holo_rgba,
                model: vertical_matrix([HOLOGRAM.0, HOLOGRAM.2, HOLOGRAM.1], HOLOGRAM.3, HOLOGRAM.4, HOLOGRAM.5),
                tint: [
                    holo_color[0] * holo_level as f32,
                    holo_color[1] * holo_level as f32,
                    holo_color[2] * holo_level as f32,
                    1.0,
                ],
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                params: [3.0, holo_time as f32, state.hologram_glitch, (HOLOGRAM.3 / HOLOGRAM.4) as f32],
                fx: [[0.0; 4]; 6],
                blend: PanelBlend::Additive,
            });
            let levels = super::kowloon::lights::LightLevels {
                bar: f64::from(level(state, "bar")),
                screen: f64::from(level(state, "screen")),
                neon: f64::from(level(state, "neon")),
                holo: f64::from(level(state, "holo")),
                stall: f64::from(level(state, "stall")),
                lamp: f64::from(level(state, "lamp")),
                pools: f64::from(level(state, "pools")),
            };
            let (_, _, rgba) = super::traffic_actor::soft_ellipse_texture(true);
            for (pool_index, pool) in super::kowloon::lights::pools(kowloon.lamp_head).into_iter().enumerate() {
                let brightness = super::kowloon::lights::pool_brightness(&pool, &levels);
                if brightness > 0.002 {
                    push_pool(
                        &mut panels,
                        format!("kowloon-pool-{}", pool_index),
                        rgba.clone(),
                        128,
                        [pool.at[0], super::kowloon::lights::POOL_Y, pool.at[1]],
                        pool.size[0],
                        pool.size[1],
                        0.0,
                        runtime.color(pool.key),
                        brightness,
                    );
                }
            }
        }
    }
    append_traffic_pool(&mut panels, state, runtime, direction);
    panels
}

fn fx_input(runtime: &MachiRuntime, frame: &RuntimeFrame, cone_level: f64) -> FxFrameInput {
    let c = |key: &str| runtime.color(key).map(f64::from);
    let palette = WeatherPalette {
        sky_bottom: c("skyBottom"),
        street_light: c("streetLight"),
        interior_light: c("interiorLight"),
        hemi_sky: c("hemiSky"),
    };
    FxFrameInput {
        weather: super::fx::weather::WeatherFrame {
            time: frame.weather.time,
            rain: frame.weather.rain,
            snow: frame.weather.snow,
            wetness: frame.weather.wetness,
            glint: frame.weather.glint,
            pixels_per_unit: frame.weather.pixels_per_unit,
        },
        colors: sync_weather_colors(palette),
        steam_wind: frame.atmosphere.wind,
        steam_color: c("hemiSky"),
        cone_color: if frame.scene_id == MachiSceneId::Kowloon { c("lampCool") } else { c("streetLight") },
        cone_level,
    }
}

impl<Message> vcore::primitive::Program<Message> for View<'_, Message> {
    type State = ViewState;
    type Primitive = Primitive;

    fn draw(&self, state: &Self::State, _cursor: mouse::Cursor, bounds: Rectangle) -> Self::Primitive {
        let scene = &self.scene;
        let tuning = tuning_values(&scene.tuning);
        let now_ms = state.clock.borrow().elapsed().as_secs_f64() * 1000.0;
        let key = song_key(scene.seed, &scene.lyrics.lines);
        {
            let mut slot = state.runtime.borrow_mut();
            if slot.is_none() {
                *slot = Some(make_runtime(scene, &tuning, bounds.width as f64, bounds.height as f64));
                *state.song_key.borrow_mut() = key;
            }
        }
        let mut runtime = state.runtime.borrow_mut();
        let runtime = runtime.as_mut().expect("runtime initialized above");
        if *state.song_key.borrow() != key || runtime.song().seed != scene.seed {
            *runtime = make_runtime(scene, &tuning, bounds.width as f64, bounds.height as f64);
            *state.song_key.borrow_mut() = key;
        }
        sync_runtime(runtime, scene, &tuning, now_ms, bounds.width as f64, bounds.height as f64);
        let palette = palette_for(scene);
        {
            let mut render_state = state.render_state.lock().expect("machi render state poisoned");
            rebuild_library_if_needed(&mut render_state, scene, &palette, key);
            render_state.ensure_scene(runtime.active_scene(), &palette);
        }
        let input = frame_input(scene, now_ms, bounds.width, bounds.height);
        let mut frame = runtime.frame(&input);
        if frame.is_none() {
            if let Some(build) = runtime.pump_scene_builder() {
                let mut render_state = state.render_state.lock().expect("machi render state poisoned");
                render_state.ensure_scene(build, &palette);
                drop(render_state);
                runtime.complete_scene_build(true);
                frame = runtime.frame(&input);
            }
        }
        let frame = frame.unwrap_or_else(|| runtime.advance(&input));
        let mut render_state = state.render_state.lock().expect("machi render state poisoned");
        render_state.ensure_scene(frame.scene_id, &palette);
        let door_shadow_redraw = apply_scene_direction(&mut render_state, runtime, &frame);
        let mut rig = light_rig(&render_state, runtime, &frame);
        rig.shadow_redraw = rig.shadow_redraw || door_shadow_redraw;
        runtime.mark_shadows_drawn();
        let camera = camera_frame(&frame);
        let sky = runtime.color("skyBottom");
        let fog_mix = frame.environment.fog as f32 * 0.35;
        let clear = [
            (sky[0] * (0.55 + fog_mix)) as f64,
            (sky[1] * (0.55 + fog_mix)) as f64,
            (sky[2] * (0.62 + fog_mix)) as f64,
            if scene.transparent { 0.0 } else { 1.0 },
        ];
        let generation = render_state.generation;
        let cone_level = match frame.scene_id {
            MachiSceneId::Konbini => f64::from(level(&render_state, "street")),
            MachiSceneId::Station => f64::from(level(&render_state, "lamp")),
            MachiSceneId::Kowloon => f64::from(level(&render_state, "lamp")),
        };
        let fx = fx_input(runtime, &frame, cone_level);
        Primitive {
            state: Arc::clone(&state.render_state),
            camera,
            rig,
            clear,
            generation,
            scene_id: frame.scene_id,
            weather_hook: WeatherHook {
                rain: frame.weather.rain,
                snow: frame.weather.snow,
                wetness: frame.weather.wetness,
            },
            fx,
            post: PostFrameSettings::from_runtime(&frame.post, frame.atmosphere.stars, frame.atmosphere.time),
            owner: Arc::downgrade(&state.owner),
        }
    }
}

pub struct Primitive {
    state: Arc<Mutex<SceneRenderState>>,
    camera: CameraFrame,
    rig: LightRig,
    clear: [f64; 4],
    generation: u64,
    scene_id: MachiSceneId,
    #[allow(dead_code)]
    weather_hook: WeatherHook,
    fx: FxFrameInput,
    post: PostFrameSettings,
    owner: Weak<AtomicBool>,
}

impl std::fmt::Debug for Primitive {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Primitive").finish_non_exhaustive()
    }
}

impl ShaderPrimitive for Primitive {
    type Pipeline = MachiGpu;

    fn prepare(
        &self,
        pipeline: &mut Self::Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &vcore::primitive::Viewport,
    ) {
        let key = self.owner.as_ptr() as usize;
        let scale = viewport.scale_factor();
        let Some(renderer) = pipeline.slot(key, self.owner.clone(), device, queue) else { return };
        renderer.prepare(device, queue, self, [bounds.width, bounds.height], scale);
    }

    fn draw(&self, _pipeline: &Self::Pipeline, _pass: &mut wgpu::RenderPass<'_>) -> bool {
        false
    }

    fn render(
        &self,
        pipeline: &Self::Pipeline,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clip_bounds: &Rectangle<u32>,
    ) {
        let key = self.owner.as_ptr() as usize;
        if let Some(renderer) = pipeline.renderer(key) {
            renderer.render(encoder, target, [clip_bounds.x, clip_bounds.y, clip_bounds.width, clip_bounds.height]);
        }
    }
}

pub struct MachiGpu {
    slots: Vec<SceneSlot>,
    format: wgpu::TextureFormat,
}

struct SceneSlot {
    key: usize,
    owner: Weak<AtomicBool>,
    renderer: folia_render::Prepared<Renderer>,
}

impl MachiGpu {
    fn slot(
        &mut self,
        key: usize,
        owner: Weak<AtomicBool>,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Option<&mut Renderer> {
        if let Some(index) = self.slots.iter().position(|slot| slot.key == key) {
            self.slots[index].owner = owner;
            return self.slots[index].renderer.poll();
        }
        let (device, queue, format) = (device.clone(), queue.clone(), self.format);
        let renderer = folia_render::Prepared::new(owner.clone(), move || Renderer::new(&device, &queue, format));
        self.slots.push(SceneSlot { key, owner, renderer });
        let index = self.slots.len() - 1;
        self.slots[index].renderer.poll()
    }

    fn renderer(&self, key: usize) -> Option<&Renderer> {
        self.slots.iter().find(|slot| slot.key == key).and_then(|slot| slot.renderer.get())
    }
}

impl vcore::CorePipeline for MachiGpu {
    fn new(_device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        MachiGpu { slots: Vec::new(), format }
    }

    fn trim(&mut self) {
        self.slots.retain(|slot| slot.owner.strong_count() > 0);
    }
}

pub struct Renderer {
    mesh: MeshRenderer,
    nobori: NoboriRenderer,
    fx: MachiFxRenderer,
    panels: PanelRenderer,
    post: MachiPostChain,
    queue: wgpu::Queue,
    geometry: Option<GeometryStore>,
    fx_geometry: Option<MachiFxGeometry>,
    geometry_generation: u64,
    prepared: Option<PreparedFrame>,
    nobori_prepared: Option<PreparedNobori>,
    nobori_frame: NoboriFrame,
    fx_prepared: Option<PreparedFxFrame>,
    panels_prepared: Option<PreparedPanels>,
    panel_specs: Vec<PanelSpec>,
    post_settings: Option<PostFrameSettings>,
    size: (u32, u32),
    clear: [f64; 4],
}

impl Renderer {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        Renderer {
            mesh: MeshRenderer::new(device, super::gpu_post::SCENE_FORMAT),
            nobori: NoboriRenderer::new(device, super::gpu_post::SCENE_FORMAT),
            fx: MachiFxRenderer::new(device, super::gpu_post::SCENE_FORMAT),
            panels: PanelRenderer::new(device, super::gpu_post::SCENE_FORMAT),
            post: MachiPostChain::new(device, queue, format),
            queue: queue.clone(),
            geometry: None,
            fx_geometry: None,
            geometry_generation: 0,
            prepared: None,
            nobori_prepared: None,
            nobori_frame: NoboriFrame::default(),
            fx_prepared: None,
            panels_prepared: None,
            panel_specs: Vec::new(),
            post_settings: None,
            size: (0, 0),
            clear: [0.0, 0.0, 0.0, 1.0],
        }
    }

    fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        primitive: &Primitive,
        bounds: [f32; 2],
        scale: f32,
    ) {
        let width = (bounds[0] * scale).max(1.0).round() as u32;
        let height = (bounds[1] * scale).max(1.0).round() as u32;
        self.size = (width, height);
        self.post.resize(device, queue, width, height);
        let state = primitive.state.lock().expect("machi render state poisoned");
        let Some(mesh_scene) = state.mesh.as_ref() else { return };
        if self.geometry_generation != primitive.generation || self.geometry.is_none() {
            self.geometry = Some(GeometryStore::new(device, mesh_scene));
            if let Some(store) = &self.geometry {
                store.upload(queue, mesh_scene.geometries());
            }
            self.fx_geometry = state.assembly(primitive.scene_id).map(|assembly| {
                let mut rng = Rng::from_str(&format!("machi-fx:{}", state.seed));
                MachiFxGeometry::new(
                    device,
                    &assembly.weather_layout,
                    FULL_QUALITY_COUNTS,
                    &mut rng,
                    &assembly.steam_sources,
                    &assembly.light_cones,
                )
            });
            self.geometry_generation = primitive.generation;
        }
        let Some(blend) = state.blend.as_ref() else { return };
        let materials =
            MaterialFrame { blend, glows: Some(&state.glows), overrides: &[], wetness: primitive.rig.wetness };
        self.prepared =
            Some(self.mesh.prepare(device, queue, mesh_scene, &primitive.camera, &primitive.rig, &materials));
        self.nobori_frame = state.nobori.clone();
        self.nobori_prepared = Some(self.nobori.prepare(
            device,
            queue,
            &primitive.camera,
            &primitive.rig,
            &self.nobori_frame,
            self.mesh.shadow_map_view(),
            self.mesh.shadow_sampler(),
        ));
        if let Some(geometry) = &self.fx_geometry {
            self.fx_prepared = Some(self.fx.prepare(queue, geometry, &primitive.camera, primitive.fx));
        }
        self.panels_prepared = Some(self.panels.prepare(device, queue, &primitive.camera, &state.panels));
        self.post_settings = Some(primitive.post);
        self.clear = primitive.clear;
    }

    fn render(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, _clip: [u32; 4]) {
        let (Some(geometry), Some(prepared), Some(settings)) = (&self.geometry, &self.prepared, &self.post_settings)
        else {
            return;
        };
        if self.size.0 == 0 || self.size.1 == 0 {
            return;
        }
        self.mesh.render(encoder, self.post.scene_color_view(), self.post.depth_view(), geometry, prepared, self.clear);
        if let Some(prepared) = &self.nobori_prepared {
            self.nobori.render(encoder, self.post.scene_color_view(), self.post.depth_view(), prepared);
        }
        if let Some(prepared) = &self.panels_prepared {
            self.panels.render(encoder, self.post.scene_color_view(), self.post.depth_view(), prepared);
        }
        if let (Some(geometry), Some(prepared)) = (&self.fx_geometry, &self.fx_prepared) {
            self.fx.render(encoder, self.post.scene_color_view(), self.post.depth_view(), geometry, prepared);
        }
        self.post.encode(&self.queue, encoder, target, settings);
    }
}

/// Canvas-only fallback for previews and GPU-less raster paths: a tilt-shift town block in
/// miniature — plinth, storefronts, signage and a lit lyric screen in the style's palette.
pub fn draw_fallback(scene: &Scene, frame: &mut folia_visualizer_core::canvas::Frame, size: folia_visualizer_core::core::Size) {
    use folia_visualizer_core::canvas::{Path, Stroke};
    if !scene.backdrop {
        return;
    }
    frame.fill_rectangle(folia_visualizer_core::core::Point::ORIGIN, size, crate::color(scene.theme.background, 1.0));
    let accent = crate::color(scene.theme.accent, 0.9);
    let primary = crate::color(scene.theme.primary, 0.85);
    let secondary = crate::color(scene.theme.secondary, 0.6);
    let cx = size.width * 0.5;
    let cy = size.height * 0.58;
    let unit = size.width.min(size.height) / 12.0;
    let plinth = Path::new(|path| {
        path.move_to(folia_visualizer_core::core::Point::new(cx - 3.6 * unit, cy));
        path.line_to(folia_visualizer_core::core::Point::new(cx, cy - 1.7 * unit));
        path.line_to(folia_visualizer_core::core::Point::new(cx + 3.6 * unit, cy));
        path.line_to(folia_visualizer_core::core::Point::new(cx, cy + 1.7 * unit));
        path.close();
    });
    frame.fill(&plinth, secondary);
    for (index, height) in [2.4f32, 3.3, 2.8].iter().enumerate() {
        let x = cx + (index as f32 - 1.0) * 1.8 * unit;
        let building = Path::rectangle(
            folia_visualizer_core::core::Point::new(x - 0.65 * unit, cy - 1.0 * unit - height * unit),
            folia_visualizer_core::core::Size::new(1.3 * unit, height * unit),
        );
        frame.fill(&building, crate::color(scene.theme.secondary, 0.72));
        for row in 0..4 {
            let lit = Path::rectangle(
                folia_visualizer_core::core::Point::new(x - 0.38 * unit, cy - 1.35 * unit - row as f32 * 0.52 * unit),
                folia_visualizer_core::core::Size::new(0.28 * unit, 0.18 * unit),
            );
            frame.fill(&lit, if row == index as u32 { accent } else { primary });
        }
    }
    let screen =
        Path::rectangle(folia_visualizer_core::core::Point::new(cx - 1.25 * unit, cy - 3.15 * unit), folia_visualizer_core::core::Size::new(2.5 * unit, 0.72 * unit));
    frame.fill(&screen, crate::color(scene.theme.background, 0.95));
    frame.stroke(&screen, Stroke::default().with_color(accent).with_width(1.4));
    let lyric =
        Path::rectangle(folia_visualizer_core::core::Point::new(cx - 0.85 * unit, cy - 2.95 * unit), folia_visualizer_core::core::Size::new(1.7 * unit, 0.16 * unit));
    frame.fill(&lyric, primary);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines() -> Vec<folia_core::Line> {
        vec![
            folia_core::Line { text: "line one".into(), start: 1.0, end: 3.0, ..Default::default() },
            folia_core::Line { text: "line two".into(), start: 5.0, end: 7.0, ..Default::default() },
        ]
    }

    fn palette() -> MachiPalette {
        resolve_palette(
            &PaletteTheme {
                background: "#09090b".into(),
                primary: "#f4f4f5".into(),
                accent: "#ff6600".into(),
                secondary: "#71717a".into(),
                word_colors: vec![],
            },
            "42",
        )
    }

    #[test]
    fn all_scene_assemblies_build_meshable_worlds() {
        let palette = palette();
        for id in [MachiSceneId::Konbini, MachiSceneId::Station, MachiSceneId::Kowloon] {
            let assembly = build_scene(id, "42", &lines(), &palette);
            assert!(assembly.root.mesh_count() > 20, "{id:?} has geometry");
            assert!(!assembly.framing_points.is_empty());
            assert!(!assembly.glows.is_empty());
            let mesh = MeshScene::new(assembly.root.clone());
            assert!(!mesh.geometries().is_empty(), "tessellated primitives exist");
        }
    }

    #[test]
    fn runtime_steps_frames_and_exposes_scene_direction() {
        let palette = palette();
        let (catalog, _) = catalog_for("42", &lines(), &palette);
        let config = MachiRuntimeConfig {
            song: MachiSongContext { seed: "42".into(), lines: lines(), ..Default::default() },
            clock_hour: 22.0,
            ..Default::default()
        };
        let mut runtime = MachiRuntime::new_ready(config, catalog);
        let mut rendered = 0;
        for step in 0..8 {
            let input = FrameInput::at(1000.0 + step as f64 * 16.7, step as f64 / 60.0);
            if runtime.frame(&input).is_some() {
                rendered += 1;
            }
        }
        assert!(rendered >= 4, "frames advance: {rendered}");
    }
    #[test]
    fn konbini_door_shadow_redraw_matches_distance_and_settle_hysteresis() {
        let step = crate::styles::machi::konbini::scene::DOOR_SHADOW_STEP;
        assert!(!door_shadow_needs_redraw(0.2, 0.2 + step * 0.9), "small motion keeps the static map");
        assert!(door_shadow_needs_redraw(0.2, 0.2 + step), "six-hundredths of travel redraws");
        assert!(door_shadow_needs_redraw(0.98, 1.0), "fully open settles with a precise final map");
        assert!(door_shadow_needs_redraw(0.02, 0.0), "fully closed settles with a precise final map");
        assert!(!door_shadow_needs_redraw(0.52, 0.53), "partial positions do not settle early");
    }

    #[test]
    fn konbini_door_updates_use_closed_rest_positions() {
        let assembly = crate::styles::machi::konbini::scene::build_konbini(&lines(), "42");
        let doors: Vec<DoorNode> = assembly
            .door_panels
            .iter()
            .enumerate()
            .map(|(index, info)| {
                let name = if info.direction < 0 { "Door/left" } else { "Door/right" };
                let Some(Node::Group { placement, .. }) = assembly.world.find(name) else { panic!("door group") };
                DoorNode { id: index as NodeId, rest_position: placement.position }
            })
            .collect();
        let updates = door_panel_updates(&doors, &assembly.door_panels, 0.5);
        assert_eq!(updates.len(), 2);
        for (update, info) in updates.iter().zip(assembly.door_panels.iter()) {
            let expected = info.closed_x + info.direction as f64 * 0.86 * 0.5;
            let x = update.position.expect("door position")[0];
            assert!((x - expected).abs() < 1e-9, "absolute rest-position slide: {x} vs {expected}");
        }
        // Recomputing the same frame is idempotent: no accumulation from the live transform.
        let again = door_panel_updates(&doors, &assembly.door_panels, 0.5);
        let xs = |items: &[TransformUpdate]| items.iter().map(|u| u.position).collect::<Vec<_>>();
        assert_eq!(xs(&updates), xs(&again));
    }

    #[test]
    fn konbini_weather_data_reaches_the_assembly_weather_layout() {
        let palette = palette();
        let scene = build_scene(MachiSceneId::Konbini, "42", &lines(), &palette);
        assert_eq!(scene.weather_layout.roofs.len(), 1);
        assert_eq!(scene.weather_layout.glints.len(), 3);
        assert!(scene.weather_layout.roofs[0].y > 3.0, "store roof captures rain above the shop");
    }

    #[test]
    fn nobori_supports_and_textured_cloth_are_integrated() {
        let palette = palette();
        let scene = build_scene(MachiSceneId::Konbini, "42", &lines(), &palette);
        assert!(scene.root.find("Nobori0").is_some(), "static pole/bar/base group is in the scene");
        let (_runtime, shared, _frame) = visual_runtime(MachiSceneId::Konbini, "night", "rain", 7.2);
        let state = shared.lock().unwrap();
        assert_eq!(state.nobori.flags.len(), 3, "konbini's three cloth flags");
        assert!(state.nobori.flags.iter().all(|flag| flag.width == 128 && flag.height == 416));
        assert!(
            state.nobori.flags.iter().any(|flag| flag.rgba.chunks_exact(4).any(|px| px[3] > 0)),
            "painted cloth pixels exist"
        );
        assert!(state.nobori.wind > 0.35, "rain increases wind");
    }

    #[test]
    fn traffic_updates_drive_x_forward_car_pose_and_wheel_spin() {
        let lane_pairs = crate::styles::machi::konbini::scene::konbini_lanes();
        let lanes: Vec<crate::styles::machi::traffic::Lane> = lane_pairs
            .chunks(2)
            .map(|pair| crate::styles::machi::traffic::Lane { from: pair[0], to: pair[1] })
            .collect();
        let seed = "42";
        let (time, pose) = (0..2000)
            .filter_map(|tick| {
                let time = tick as f64 * 0.1;
                crate::styles::machi::traffic_actor::car_pose(time, seed, &lanes, 0.9).map(|pose| (time, pose))
            })
            .next()
            .expect("a car passes within the scan");
        let node_ids: Vec<TrafficNodeIds> = (0..crate::styles::machi::traffic_actor::CAR_COLORS.len())
            .map(|index| TrafficNodeIds {
                body: Some((index * 10) as NodeId),
                wheels: std::array::from_fn(|wheel| Some((index * 10 + wheel + 1) as NodeId)),
            })
            .collect();
        let updates = traffic_updates(&lanes, &node_ids, 0.0, time, seed, 0.9, true);
        let car = updates
            .iter()
            .find(|update| update.node == (pose.color_index * 10) as NodeId)
            .expect("active colour placement");
        assert_eq!(car.rotation_y, Some(pose.rotation_y), "x-forward mesh uses the actor heading directly");
        let wheel_base = pose.color_index * 10 + 1;
        let wheels = updates
            .iter()
            .filter(|update| ((wheel_base as NodeId)..(wheel_base as NodeId + 4)).contains(&update.node))
            .count();
        assert_eq!(wheels, 4, "every wheel receives the spin transform");
        assert!(updates.iter().any(|update| update.node == wheel_base as NodeId && update.quaternion.is_some()));
    }

    include!("view_tests_extra.rs");
}
