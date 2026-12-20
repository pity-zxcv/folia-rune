use serde_json::{json, Value};

pub fn folium_kinds() -> Value {
    json!({
        "visualizers":{"use":"歌词动画模式","uiOnly":false,"permission":null,"mounts":{"visualizer":"visualizer","visualizer-settings":"settings"}},
        "tunings":{"use":"给声明了 Folium 可调键的内置模式调参","uiOnly":false,"permission":null,"mounts":{"tuning":"settings"}},
        "commands":{"use":"命令：出现在模组面板与命令面板","uiOnly":true,"permission":null,"mounts":{}},
        "backgrounds":{"use":"背景类型（出现在背景选择器，预览与导出同样生效）","uiOnly":false,"permission":null,"mounts":{"background":"background","background-settings":"settings"}},
        "stageLayers":{"use":"播放页图层","uiOnly":true,"permission":"stageLayers","mounts":{"stage-layer":"stageLayer"}},
        "settingsSections":{"use":"模组自己的设置，显示在模组面板里该模组展开后的区域","uiOnly":false,"permission":null,"mounts":{"settings-section":"settings"}},
        "playerPanelTabs":{"use":"播放器面板的标签页","uiOnly":true,"permission":null,"mounts":{"panel-tab":"panelTab"}},
        "homeTabs":{"use":"首页导航末尾的整页（网格与 Bravais 首页都有），用 `folium.ui.openHomeTab` 打开","uiOnly":true,"permission":null,"mounts":{"home-tab":"homeTab"}},
        "progressButtons":{"use":"进度条左右的按钮（`progress.leading` / `progress.trailing`）","uiOnly":true,"permission":null,"mounts":{"progress-button":"progressButton"}},
        "progressLayers":{"use":"叠在进度条轨道上的图层","uiOnly":true,"permission":null,"mounts":{"progress-layer":"progressLayer"}},
        "styles":{"use":"模组 CSS，只针对公开 part","uiOnly":true,"permission":null,"mounts":{}}
    })
}

pub fn folium_kind_names() -> Vec<&'static str> {
    vec!["visualizers","tunings","commands","backgrounds","stageLayers","settingsSections","playerPanelTabs","homeTabs","progressButtons","progressLayers","styles"]
}

pub fn folium_entry_notice_words() -> Value {
    let kinds = folium_kinds();
    let mut merged = serde_json::Map::new();
    for name in folium_kind_names() {
        if let Some(mounts) = kinds.get(name).and_then(|kind| kind.get("mounts")).and_then(Value::as_object) {
            for (mount, words) in mounts { merged.insert(mount.clone(), words.clone()); }
        }
    }
    Value::Object(merged)
}

pub fn folium_mount_name(kind: &str, words: &str) -> Result<String, String> {
    let kinds = folium_kinds();
    let mounts = kinds.get(kind).and_then(|kind| kind.get("mounts")).and_then(Value::as_object);
    if let Some(mounts) = mounts {
        if let Some((name, _)) = mounts.iter().find(|(_, value)| value.as_str() == Some(words)) {
            return Ok(name.clone());
        }
    }
    Err(format!("kinds.ts: {kind} has no container with the words \"{words}\""))
}
