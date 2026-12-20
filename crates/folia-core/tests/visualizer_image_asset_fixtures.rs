use folia_core::{
    build_stored_monet_portrait_image, build_stored_visualizer_image_asset, is_supported_monet_portrait_file,
    is_supported_visualizer_image_file,
};
use serde_json::{Value, json};

#[test]
fn visualizer_image_asset_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/visualizer-image-fixture.json")).unwrap();
    let files = [
        ("png-mime", "x.bin", "image/png"),
        ("png-ext", "X.PNG", ""),
        ("jpeg-ext", "x.jpeg", "text/plain"),
        ("svg-ext", "x.svg", ""),
        ("txt", "x.txt", "text/plain"),
        ("noext-empty", "x", ""),
    ];
    let supported = files
        .into_iter()
        .map(|(name, file_name, mime)| {
            json!([
                name,
                is_supported_visualizer_image_file(file_name, mime),
                is_supported_monet_portrait_file(file_name, mime)
            ])
        })
        .collect::<Vec<_>>();
    assert_eq!(json!(supported), fixture["supported"]);
    let built = build_stored_visualizer_image_asset("portrait.webp", "", vec![1, 2], 123456);
    assert_eq!(built.id, fixture["built"]["id"].as_str().unwrap());
    assert_eq!(built.name, fixture["built"]["name"].as_str().unwrap());
    assert_eq!(built.mime_type, fixture["built"]["mimeType"].as_str().unwrap());
    assert_eq!(built.blob.len() as u64, fixture["built"]["blobSize"].as_u64().unwrap());
    let monet = build_stored_monet_portrait_image("portrait.webp", "", vec![1, 2], 123456);
    assert_eq!(monet, built);
    assert_eq!(monet.id, fixture["monet"]["id"].as_str().unwrap());
}
