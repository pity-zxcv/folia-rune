use folia_app_rune::settings::AppSettings;
use folia_app_rune::url_background_host::{selected_item, UrlBackgroundHost};
use folia_visualizer::url_background::{file_url, write_list, UrlBackgroundItem, LIST_KEY, SELECTED_KEY};

const PNG_1X1: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 31, 21, 196,
    137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 218, 99, 252, 207, 192, 80, 15, 0, 4, 133, 1, 128, 132, 169, 140, 33, 0, 0,
    0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

#[test]
fn selected_local_file_image_loads_through_rune_cache() {
    let root = std::env::temp_dir().join(format!("folia-url-background-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let image_path = root.join("wall.png");
    std::fs::write(&image_path, PNG_1X1).unwrap();

    let item = UrlBackgroundItem {
        id: "local".into(),
        url: file_url(&image_path).unwrap(),
        note: "Local".into(),
    };
    let mut settings = AppSettings::in_memory();
    settings.visualizer.tables.insert(LIST_KEY.into(), write_list(&[item.clone()]));
    settings.visualizer.tables.insert(SELECTED_KEY.into(), toml::Value::String(item.id.clone()));

    assert_eq!(selected_item(&settings), Some(item));
    let host = UrlBackgroundHost::default();
    let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
    let image = host.image(&settings, &cache, 1.0).expect("local file image handle");
    for _ in 0..100 {
        if image.size().is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(image.size(), Some([1, 1]));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn changing_selection_replaces_the_cached_handle_key() {
    let mut settings = AppSettings::in_memory();
    let first = UrlBackgroundItem { id: "a".into(), url: "file:///C:/missing/a.png".into(), note: "A".into() };
    let second = UrlBackgroundItem { id: "b".into(), url: "file:///C:/missing/b.png".into(), note: "B".into() };
    settings.visualizer.tables.insert(LIST_KEY.into(), write_list(&[first, second]));
    settings.visualizer.tables.insert(SELECTED_KEY.into(), toml::Value::String("a".into()));

    let host = UrlBackgroundHost::default();
    let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
    let first_handle = host.image(&settings, &cache, 1.0).unwrap();
    settings.visualizer.tables.insert(SELECTED_KEY.into(), toml::Value::String("b".into()));
    let second_handle = host.image(&settings, &cache, 1.0).unwrap();
    assert_ne!(first_handle.id(), second_handle.id());
}


#[test]
fn remote_image_response_downloads_decodes_and_caches() {
    use std::io::{Read, Write};

    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut request = [0u8; 1024];
            let _ = stream.read(&mut request);
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                PNG_1X1.len()
            );
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(PNG_1X1).unwrap();
        }
    });

    let url = format!("http://127.0.0.1:{port}/wall-without-extension");
    let item = UrlBackgroundItem { id: "remote".into(), url: url.clone(), note: "Remote".into() };
    let mut settings = AppSettings::in_memory();
    settings.visualizer.tables.insert(LIST_KEY.into(), write_list(&[item]));
    settings.visualizer.tables.insert(SELECTED_KEY.into(), toml::Value::String("remote".into()));

    let host = UrlBackgroundHost::default();
    let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
    let _ = host.image(&settings, &cache, 1.0);
    let mut decoded = None;
    for _ in 0..200 {
        if let Some(image) = host.image(&settings, &cache, 1.0) {
            if image.size().is_some() {
                decoded = image.size();
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(decoded, Some([1, 1]));
}
