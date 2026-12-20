use base64::Engine;
use folia_obs::{
    NamedImageAsset, ObsCssAssetEncoder, ObsCssCanvasMime, ObsCssSourceBlob, ObsCustomCssAssets,
    ObsCustomCssTuningSources, build_obs_custom_css,
};
use ring::digest;
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/obs-custom-css-producer-fixture.json")).unwrap()
}

struct FixtureEncoder<'a> {
    mock: &'a Value,
}

impl ObsCssAssetEncoder for FixtureEncoder<'_> {
    fn read_source_blob(&mut self, source_url: &str) -> Option<ObsCssSourceBlob> {
        let blob = self.mock["blobs"].get(source_url)?;
        let bytes = if let Some(text) = blob["text"].as_str() {
            text.as_bytes().to_vec()
        } else {
            vec![b'x'; blob["size"].as_u64().unwrap() as usize]
        };
        Some(ObsCssSourceBlob { mime_type: blob["type"].as_str().unwrap().to_owned(), bytes })
    }

    fn encode_bounded_data_url(
        &mut self,
        source_url: &str,
        max_size: usize,
        mime_type: ObsCssCanvasMime,
        quality: Option<f64>,
    ) -> Option<String> {
        let dimensions = self.mock["dimensions"].get(source_url)?;
        let natural_width = dimensions[0].as_f64().unwrap();
        let natural_height = dimensions[1].as_f64().unwrap();
        if natural_width == 0.0 || natural_height == 0.0 {
            return None;
        }
        let scale = (max_size as f64 / natural_width.max(natural_height)).min(1.0);
        let width = (natural_width * scale).round().max(1.0) as u32;
        let height = (natural_height * scale).round().max(1.0) as u32;
        let quality_text =
            quality.map(|value| if value.fract() == 0.0 { format!("{}", value as i64) } else { value.to_string() });
        let payload = format!(
            "canvas:{source_url}:{width}x{height}:{}:{}",
            mime_type.as_str(),
            quality_text.as_deref().unwrap_or("")
        );
        Some(format!(
            "data:{};base64,{}",
            mime_type.as_str(),
            base64::engine::general_purpose::STANDARD.encode(payload.as_bytes())
        ))
    }
}

fn asset(value: &Value) -> NamedImageAsset {
    NamedImageAsset {
        id: value["id"].as_str().unwrap().to_owned(),
        name: value["name"].as_str().unwrap().to_owned(),
        url: value["url"].as_str().unwrap().to_owned(),
    }
}

fn optional_asset(value: &Value) -> Option<NamedImageAsset> {
    if value.is_null() { None } else { Some(asset(value)) }
}

fn asset_list(value: &Value) -> Vec<NamedImageAsset> {
    value.as_array().unwrap().iter().map(asset).collect()
}

fn sha256_hex(text: &str) -> String {
    digest::digest(&digest::SHA256, text.as_bytes()).as_ref().iter().map(|byte| format!("{byte:02x}")).collect()
}

fn run_case(fixture: &Value, name: &str) -> Option<folia_obs::BuildObsCustomCssResult> {
    let case = &fixture["cases"][name];
    let sources = &case["sources"];
    let tunings = ObsCustomCssTuningSources {
        monet_background_source: sources["monetBackground"].as_str().unwrap(),
        nomand_background_image_source: sources["nomandBackground"].as_str().unwrap(),
        monet_portrait_source: sources["portrait"].as_str().unwrap(),
        cappella_emoji_pack_source: sources["emojis"].as_str().unwrap(),
        cappella_avatar_source: sources["avatars"].as_str().unwrap(),
    };
    let background = optional_asset(&case["assets"]["monetBackgroundImage"]);
    let portrait = optional_asset(&case["assets"]["monetPortraitImage"]);
    let emojis = asset_list(&case["assets"]["cappellaCustomEmojiImages"]);
    let avatars = asset_list(&case["assets"]["cappellaCustomAvatarImages"]);
    let assets = ObsCustomCssAssets {
        monet_background_image: background.as_ref(),
        monet_portrait_image: portrait.as_ref(),
        cappella_custom_emoji_images: &emojis,
        cappella_custom_avatar_images: &avatars,
    };
    let mut encoder = FixtureEncoder { mock: &fixture["mock"] };
    build_obs_custom_css(&tunings, &assets, &mut encoder)
}

#[test]
fn custom_css_producer_matches_upstream_generated_fixture() {
    let fixture = fixture();

    assert!(run_case(&fixture, "none").is_none());
    assert_eq!(fixture["cases"]["none"]["result"], Value::Null);

    for name in ["canvasMixed", "rawGif"] {
        let actual = run_case(&fixture, name).unwrap();
        let expected = &fixture["cases"][name]["result"];
        assert_eq!(actual.css, expected["css"].as_str().unwrap(), "{name} css");
        assert_eq!(actual.css.len(), expected["cssLength"].as_u64().unwrap() as usize, "{name} length");
        assert_eq!(sha256_hex(&actual.css), expected["cssSha256"].as_str().unwrap(), "{name} sha256");
        assert_eq!(
            actual.degraded_gif_count,
            expected["degradedGifCount"].as_u64().unwrap() as usize,
            "{name} degraded"
        );
    }

    let actual = run_case(&fixture, "downgrade").unwrap();
    let expected = &fixture["cases"]["downgrade"]["result"];
    assert_eq!(actual.css.len(), expected["cssLength"].as_u64().unwrap() as usize);
    assert_eq!(sha256_hex(&actual.css), expected["cssSha256"].as_str().unwrap());
    assert_eq!(actual.degraded_gif_count, expected["degradedGifCount"].as_u64().unwrap() as usize);
}

#[test]
fn memory_asset_encoder_decodes_resizes_and_preserves_png_alpha() {
    use folia_obs::{OBS_CSS_BACKGROUND_QUALITY, ObsCssMemoryAssetEncoder};
    use image::ImageEncoder;

    let rgba = image::ImageBuffer::from_pixel(2000, 1000, image::Rgba([20, 80, 160, 128]));
    let mut png_bytes = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png_bytes)
        .write_image(rgba.as_raw(), 2000, 1000, image::ExtendedColorType::Rgba8)
        .unwrap();

    let mut encoder = ObsCssMemoryAssetEncoder::new();
    encoder.insert_blob("blob:memory", "image/png", png_bytes);
    let jpeg = encoder
        .encode_bounded_data_url("blob:memory", 1280, ObsCssCanvasMime::Jpeg, Some(OBS_CSS_BACKGROUND_QUALITY))
        .unwrap();
    assert!(jpeg.starts_with("data:image/jpeg;base64,"));
    let jpeg_bytes =
        base64::engine::general_purpose::STANDARD.decode(jpeg.trim_start_matches("data:image/jpeg;base64,")).unwrap();
    let decoded_jpeg = image::load_from_memory(&jpeg_bytes).unwrap();
    assert_eq!((decoded_jpeg.width(), decoded_jpeg.height()), (1280, 640));

    let png = encoder.encode_bounded_data_url("blob:memory", 256, ObsCssCanvasMime::Png, None).unwrap();
    assert!(png.starts_with("data:image/png;base64,"));
    let png_bytes =
        base64::engine::general_purpose::STANDARD.decode(png.trim_start_matches("data:image/png;base64,")).unwrap();
    let decoded_png = image::load_from_memory(&png_bytes).unwrap().to_rgba8();
    assert_eq!((decoded_png.width(), decoded_png.height()), (256, 128));
    assert_eq!(decoded_png.get_pixel(10, 10)[3], 128);
}

#[test]
fn memory_asset_encoder_rasterizes_svg_before_canvas_bounds() {
    use folia_obs::ObsCssMemoryAssetEncoder;

    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="800" height="400"><rect width="800" height="400" fill="#204060"/></svg>"##;
    let mut encoder = ObsCssMemoryAssetEncoder::new();
    encoder.insert_blob("blob:svg", "image/svg+xml", svg.to_vec());
    let png = encoder.encode_bounded_data_url("blob:svg", 256, ObsCssCanvasMime::Png, None).unwrap();
    let bytes =
        base64::engine::general_purpose::STANDARD.decode(png.trim_start_matches("data:image/png;base64,")).unwrap();
    let decoded = image::load_from_memory(&bytes).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (256, 128));
}
