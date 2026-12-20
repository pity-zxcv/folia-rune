// machi (町) — the 3D night-town miniature: lyric signage on buildings across three
// seeded street scenes, shot with an orthographic tilt-shift camera. Logic-first port:
// pure math and scene layout first, GPU mesh/post foundation after.

pub mod beat_fx;
pub mod board_layout;
pub mod camera;
pub mod camera_controls;
pub mod clock;
pub mod director;
pub mod environment;
pub mod fx;
pub mod gpu;
pub mod gpu_camera;
pub mod gpu_fx;
pub mod gpu_light;
pub mod gpu_mesh;
pub mod gpu_nobori;
pub mod gpu_panels;
pub mod gpu_post;
pub mod konbini;
pub mod kowloon;
pub mod led_strip;
pub mod lens;
pub mod lyric_screen;
pub mod materials;
pub mod mesh_ir;
pub mod nobori;
pub mod paint_ir;
pub mod paint_raster;
pub mod palette;
pub mod plinth;
pub mod quality;
pub mod runtime;
pub mod sheen;
pub mod sign_raster;
pub mod signs;
pub mod sky_lights;
pub mod station;
pub mod traffic;
pub mod traffic_actor;
pub mod tuning;
pub mod types;
pub mod view;
