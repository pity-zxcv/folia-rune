// Folium manifest validation and version/dependency rules, mirrored from the original host.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde_json::Value;
use url::Url;

const MANIFEST_VERSIONS: [u8; 2] = [1, 2];
const SECRET_SLOTS_MAX: usize = 64;
const KNOWN_PERMISSIONS: [&str; 18] = [
    "filesystem.data",
    "playback.read",
    "playback.control",
    "playback.queue",
    "equalizer.control",
    "visualizer.renderQuality",
    "visualizer.mode",
    "visualizer.tuning",
    "visualizer.beatEffects",
    "visualizer.background",
    "visualizer.animationIntensity",
    "theme.write",
    "render.export",
    "net.fetch",
    "net.embed",
    "stageLayers",
    "platform.netease.read",
    "platform.netease.write",
];
const KNOWN_EXPERIMENTAL: [&str; 6] =
    ["omni.providers", "omni.hooks", "ponder.targets", "player.layout", "remote.actions", "platform.raw"];
const PLATFORM_RAW_EXPERIMENTAL: &str = "platform.raw";
const NET_EMBED_PERMISSION: &str = "net.embed";
const SOURCE_CAPABILITIES: [(&str, u32); 15] = [
    ("search", 1),
    ("songs", 1),
    ("playback.audio", 1),
    ("playback.external", 1),
    ("playback.surface", 1),
    ("reports", 1),
    ("lyrics", 1),
    ("auth", 1),
    ("library", 1),
    ("catalog", 1),
    ("recommendations", 1),
    ("explore", 1),
    ("mutations", 1),
    ("covers", 1),
    ("raw", 1),
];
const MANIFEST_FIELDS: [&str; 22] = [
    "folium",
    "id",
    "name",
    "version",
    "author",
    "description",
    "main",
    "client",
    "depends",
    "permissions",
    "experimental",
    "embedOrigins",
    "folia",
    "preview",
    "sources",
    "locales",
    "assets",
    "secrets",
    "contexts",
    "native",
    "repository",
    "bugs",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalizedText {
    Text(String),
    Locales(BTreeMap<String, String>),
}

impl LocalizedText {
    pub fn plain(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            Self::Locales(_) => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dependency {
    pub id: String,
    pub range: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientContext {
    Main,
    Export,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceClaims {
    pub id: String,
    pub store_keys: Vec<String>,
    pub partitions: Vec<String>,
    pub user_data_dirs: Vec<String>,
    pub legacy_cache_dirs: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceDeclaration {
    pub id: String,
    pub name: Option<LocalizedText>,
    pub requires: Vec<String>,
    pub keep_for_matching: Option<bool>,
    pub off_by_default: Option<bool>,
    pub enable_notice: Option<LocalizedText>,
    pub claims: Option<SourceClaims>,
    pub certificate_exceptions: Vec<String>,
    pub lyric_relay_hosts: Vec<String>,
    pub self_signed_user_servers: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Manifest {
    pub folium: u8,
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: Option<String>,
    pub description: Option<String>,
    pub main: Option<String>,
    pub client: Option<String>,
    pub depends: Vec<String>,
    pub permissions: Vec<String>,
    pub experimental: Vec<String>,
    pub embed_origins: Vec<String>,
    pub folia: Option<String>,
    pub preview: Option<String>,
    pub sources: Option<Vec<SourceDeclaration>>,
    pub locales: Option<String>,
    pub assets: Option<String>,
    pub secrets: Vec<String>,
    pub contexts: Vec<ClientContext>,
    pub native: Vec<String>,
    pub repository: Option<String>,
    pub bugs: Option<String>,
}

impl Manifest {
    /// Folium 2 source mods declare `sources`; ordinary UI/library mods leave the field out entirely.
    pub fn is_source_mod(&self) -> bool {
        self.folium == 2 && self.sources.as_ref().is_some_and(|sources| !sources.is_empty())
    }

    /// The host-wide id of one of this mod's sources: `folium.<mod>.<source>`.
    pub fn full_source_id(&self, source: &str) -> String {
        format!("folium.{}.{}", self.id, source)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestError {
    pub errors: Vec<String>,
}

impl fmt::Display for ManifestError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "invalid mod manifest: {}", self.errors.join("; "))
    }
}

impl std::error::Error for ManifestError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestValidation {
    pub manifest: Option<Manifest>,
    pub errors: Vec<String>,
    /// Transitional Folium 1.x compatibility warnings. Unknown fields currently land here,
    /// just as in the original host; they become hard errors when the deprecated reader is removed.
    pub warnings: Vec<String>,
}

pub fn parse_manifest(text: &str) -> Result<Manifest, ManifestError> {
    let validation = validate_manifest(text);
    match validation.manifest {
        Some(manifest) => Ok(manifest),
        None => Err(ManifestError { errors: validation.errors }),
    }
}

pub fn validate_manifest(text: &str) -> ManifestValidation {
    let raw = match serde_json::from_str::<Value>(text) {
        Ok(raw) => raw,
        Err(_) => {
            return ManifestValidation {
                manifest: None,
                errors: vec!["manifest is not valid JSON".to_owned()],
                warnings: Vec::new(),
            };
        }
    };
    let Some(object) = raw.as_object() else {
        return ManifestValidation {
            manifest: None,
            errors: vec!["manifest root must be a JSON object".to_owned()],
            warnings: Vec::new(),
        };
    };

    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    for field in object.keys() {
        if !MANIFEST_FIELDS.contains(&field.as_str()) {
            warnings.push(format!("unknown field \"{field}\" in mod.json; Folium 2 refuses it"));
        }
    }

    let folium = object.get("folium").and_then(Value::as_u64).and_then(|value| u8::try_from(value).ok()).unwrap_or(0);
    if !MANIFEST_VERSIONS.contains(&folium) {
        errors.push(format!(
            "unsupported folium version {}; this host reads folium 1 and 2",
            object.get("folium").unwrap_or(&Value::Null)
        ));
    }

    let id = string_field(object, "id").unwrap_or_default();
    if !valid_mod_id(&id) {
        errors.push("mod.id is required and must match /^[a-z0-9][a-z0-9-]*$/".to_owned());
    }
    let name = string_field(object, "name").unwrap_or_default();
    if name.trim().is_empty() {
        errors.push("mod.name is required".to_owned());
    } else if js_len(&name) > 64 {
        errors.push("mod.name is limited to 64 characters".to_owned());
    }
    let version = string_field(object, "version").unwrap_or_default();
    if parse_version(&version).is_none() {
        errors.push("mod.version must be a semantic version like 1.2.3".to_owned());
    }

    let main = nullable_string_field(object, "main");
    let client = nullable_string_field(object, "client");
    let main_present = object.get("main").is_some_and(|value| !value.is_null());
    let client_present = object.get("client").is_some_and(|value| !value.is_null());
    if main.is_none() && client.is_none() {
        errors.push("a mod needs at least one entry: \"main\" (Node) or \"client\" (renderer)".to_owned());
    }
    if main_present && main.is_none() {
        errors.push("mod.main must be a single .cjs/.js file name inside the mod directory".to_owned());
    } else if let Some(main) = &main
        && (main.is_empty() || main.contains(['/', '\\']) || !(main.ends_with(".js") || main.ends_with(".cjs")))
    {
        errors.push("mod.main must be a single .cjs/.js file name inside the mod directory".to_owned());
    }
    if client_present && client.is_none() {
        errors.push("mod.client must be a relative .mjs/.js path inside the mod directory".to_owned());
    } else if let Some(client) = &client
        && (!safe_relative_path(client) || !(client.ends_with(".js") || client.ends_with(".mjs")))
    {
        errors.push("mod.client must be a relative .mjs/.js path inside the mod directory".to_owned());
    }
    let preview = nullable_string_field(object, "preview");
    let preview_present = object.get("preview").is_some_and(|value| !value.is_null());
    if preview_present && preview.is_none() {
        errors.push("mod.preview must be a relative .png/.jpg/.webp path inside the mod directory".to_owned());
    } else if let Some(preview) = &preview {
        let lower = preview.to_ascii_lowercase();
        if !safe_relative_path(preview)
            || !(lower.ends_with(".png")
                || lower.ends_with(".jpg")
                || lower.ends_with(".jpeg")
                || lower.ends_with(".webp"))
        {
            errors.push("mod.preview must be a relative .png/.jpg/.webp path inside the mod directory".to_owned());
        }
    }

    if let Some(list) = object.get("depends").and_then(Value::as_array) {
        for item in list.iter().filter(|item| !item.is_string()) {
            errors.push(format!("invalid dependency entry {item}"));
        }
    }
    let mut depends = string_list_field(object, "depends");
    let mut dependency_ids = BTreeSet::new();
    for dependency in &depends {
        match parse_dependency(dependency) {
            Ok(parsed) => {
                if !dependency_ids.insert(parsed.id.clone()) {
                    errors.push(format!("duplicate dependency \"{}\"", parsed.id));
                }
            }
            Err(error) => errors.push(error),
        }
    }

    if let Some(list) = object.get("permissions").and_then(Value::as_array) {
        for item in list.iter().filter(|item| !item.is_string()) {
            errors.push(format!("unknown or unsupported permission {item}"));
        }
    }
    let declared_permissions = string_list_field(object, "permissions");
    let mut permissions = Vec::new();
    for permission in &declared_permissions {
        let replacement = match permission.as_str() {
            "runtime.playback" => Some("playback.read"),
            "ui.stage" => Some("stageLayers"),
            _ => None,
        };
        if let Some(replacement) = replacement {
            warnings.push(format!("mod.json permission \"{permission}\": removed in Folium 2, use \"{replacement}\""));
            if !declared_permissions.iter().any(|declared| declared == replacement) {
                permissions.push(replacement.to_owned());
            }
        } else {
            permissions.push(permission.clone());
        }
    }
    let mut permission_ids = BTreeSet::new();
    for permission in &permissions {
        // Folium 1.7: platform.<id>.read/write are an open permission family, one pair per
        // platform callable through experimental platform.raw; the fixed table is only the
        // non-platform permissions plus the built-in rows shared with older manifests.
        if !KNOWN_PERMISSIONS.contains(&permission.as_str()) && parse_platform_permission(permission).is_none() {
            errors.push(format!("unknown or unsupported permission {permission}"));
            continue;
        }
        if !permission_ids.insert(permission.clone()) {
            errors.push(format!("duplicate permission \"{permission}\""));
        }
    }

    if let Some(list) = object.get("experimental").and_then(Value::as_array) {
        for item in list.iter().filter(|item| !item.is_string()) {
            errors.push(format!("unknown experimental feature {item}"));
        }
    }
    let experimental = string_list_field(object, "experimental");
    for feature in &experimental {
        if !KNOWN_EXPERIMENTAL.contains(&feature.as_str()) {
            errors.push(format!("unknown experimental feature {feature}"));
        }
    }
    for permission in &permission_ids {
        let Some((platform, access)) = parse_platform_permission(permission) else { continue };
        if !experimental.iter().any(|feature| feature == PLATFORM_RAW_EXPERIMENTAL) {
            errors.push(format!("permission {permission} needs \"{PLATFORM_RAW_EXPERIMENTAL}\" under experimental"));
        }
        if access == "write" && !permission_ids.contains(&format!("platform.{platform}.read")) {
            errors.push(format!("permission {permission} needs platform.{platform}.read as well"));
        }
    }

    if let Some(list) = object.get("embedOrigins").and_then(Value::as_array) {
        for item in list.iter().filter(|item| !item.is_string()) {
            errors.push(format!("embedOrigins entry {item} must be a bare https origin like \"https://example.com\""));
        }
    }
    let embed_origins = string_list_field(object, "embedOrigins");
    for origin in &embed_origins {
        if !is_https_origin(origin) {
            errors.push(format!(
                "embedOrigins entry \"{origin}\" must be a bare https origin like \"https://example.com\""
            ));
        }
    }
    if !embed_origins.is_empty() && !permission_ids.contains(NET_EMBED_PERMISSION) {
        errors.push("embedOrigins requires the net.embed permission".to_owned());
    }

    let folia = nullable_string_field(object, "folia");
    let folia_present = object.get("folia").is_some_and(|value| !value.is_null());
    if folia_present && folia.is_none() {
        errors.push("mod.folia is not a supported version range (e.g. \">=0.7.0 <0.8.0\")".to_owned());
    } else if let Some(range) = &folia
        && parse_host_range(range).is_none()
    {
        errors.push(format!("mod.folia \"{range}\" is not a supported version range (e.g. \">=0.7.0 <0.8.0\")"));
    }

    validate_folium2(object, folium, client_present, &mut errors);

    if errors.is_empty() {
        let manifest = Manifest {
            folium,
            id,
            name,
            version,
            author: nullable_string_field(object, "author"),
            description: nullable_string_field(object, "description"),
            main,
            client,
            depends: {
                depends.shrink_to_fit();
                depends
            },
            permissions,
            experimental,
            embed_origins,
            folia,
            preview,
            sources: parse_sources(object.get("sources")),
            locales: nullable_string_field(object, "locales"),
            assets: nullable_string_field(object, "assets"),
            secrets: string_list_field(object, "secrets"),
            contexts: parse_contexts(object.get("contexts")),
            native: string_list_field(object, "native"),
            repository: nullable_string_field(object, "repository"),
            bugs: nullable_string_field(object, "bugs"),
        };
        ManifestValidation { manifest: Some(manifest), errors, warnings }
    } else {
        ManifestValidation { manifest: None, errors, warnings }
    }
}

fn validate_folium2(object: &serde_json::Map<String, Value>, folium: u8, has_client: bool, errors: &mut Vec<String>) {
    const FOLIUM2_FIELDS: [&str; 8] =
        ["sources", "locales", "assets", "secrets", "contexts", "native", "repository", "bugs"];
    let present: Vec<&str> = FOLIUM2_FIELDS
        .iter()
        .copied()
        .filter(|field| object.get(*field).is_some_and(|value| !value.is_null()))
        .collect();
    if folium != 2 {
        for field in present {
            errors.push(format!("\"{field}\" needs \"folium\": 2"));
        }
        return;
    }

    if let Some(sources_value) = object.get("sources").filter(|value| !value.is_null()) {
        if let Some(sources) = sources_value.as_array().filter(|sources| !sources.is_empty()) {
            let mut ids = BTreeSet::new();
            for (index, source) in sources.iter().enumerate() {
                validate_source(source, &format!("sources[{index}]"), &mut ids, errors);
            }
            if !has_client {
                errors.push("a source mod needs a \"client\" entry: its sources are registered there".to_owned());
            }
        } else {
            errors.push(
                "mod.sources must list at least one source; a mod without sources leaves the field out".to_owned(),
            );
        }
    }
    for field in ["locales", "assets"] {
        if let Some(value) = object.get(field).filter(|value| !value.is_null())
            && !value.as_str().is_some_and(safe_relative_path)
        {
            errors.push(format!("mod.{field} must be a relative folder path inside the mod directory"));
        }
    }
    if let Some(value) = object.get("secrets").filter(|value| !value.is_null()) {
        let valid_shape =
            value.as_array().is_some_and(|list| list.iter().all(|item| item.as_str().is_some_and(valid_secret_slot)));
        if !valid_shape {
            errors.push(
                "mod.secrets must be a list of key names matching /^[A-Za-z0-9][A-Za-z0-9_.-]{0,127}$/".to_owned(),
            );
        } else {
            let secrets = string_list_field(object, "secrets");
            if secrets.len() > SECRET_SLOTS_MAX {
                errors.push(format!("mod.secrets has at most {SECRET_SLOTS_MAX} keys"));
            }
            if secrets.iter().collect::<BTreeSet<_>>().len() != secrets.len() {
                errors.push("mod.secrets lists a key twice".to_owned());
            }
        }
    }
    if let Some(value) = object.get("contexts").filter(|value| !value.is_null()) {
        let valid = value.as_array().is_some_and(|list| {
            !list.is_empty() && list.iter().all(|item| matches!(item.as_str(), Some("main" | "export")))
        });
        if !valid {
            errors.push("mod.contexts must list where the client runs: \"main\", \"export\"".to_owned());
        } else if object.get("sources").is_some_and(|sources| !sources.is_null())
            && value.as_array().is_some_and(|list| list.iter().any(|item| item.as_str() == Some("export")))
        {
            errors.push(
                "a source mod's client never runs in the export window; leave \"export\" out of mod.contexts"
                    .to_owned(),
            );
        }
    }
    for field in ["repository", "bugs"] {
        if let Some(value) = object.get(field).filter(|value| !value.is_null())
            && !value.as_str().is_some_and(is_https_link)
        {
            errors.push(format!("mod.{field} must be an https link like \"https://github.com/me/my-mod\""));
        }
    }
    if let Some(value) = object.get("native").filter(|value| !value.is_null()) {
        let valid =
            value.as_array().is_some_and(|list| list.iter().all(|item| item.as_str().is_some_and(valid_native_name)));
        if !valid {
            errors.push("mod.native must be a list of names matching /^[a-z0-9][a-z0-9-]{0,63}$/".to_owned());
        }
    }
}

fn validate_source(source: &Value, where_: &str, ids: &mut BTreeSet<String>, errors: &mut Vec<String>) {
    let Some(object) = source.as_object() else {
        errors.push(format!("{where_} must be an object"));
        return;
    };
    const SOURCE_FIELDS: [&str; 10] = [
        "id",
        "name",
        "requires",
        "keepForMatching",
        "offByDefault",
        "enableNotice",
        "claims",
        "certificateExceptions",
        "lyricRelayHosts",
        "selfSignedUserServers",
    ];
    for field in object.keys() {
        if !SOURCE_FIELDS.contains(&field.as_str()) {
            errors.push(format!("{where_} has an unknown field \"{field}\""));
        }
    }
    let id = object.get("id").and_then(Value::as_str).unwrap_or("");
    if !valid_source_id(id) {
        errors.push(format!("{where_}.id must match /^[A-Za-z0-9][A-Za-z0-9_-]{{0,63}}$/"));
    } else if !ids.insert(id.to_owned()) {
        errors.push(format!("{where_}.id \"{id}\" is listed twice"));
    }
    if !object.get("name").is_some_and(valid_source_name) {
        errors.push(format!("{where_}.name must be a string of at most 64 characters, or one per language"));
    }
    if let Some(requires) = object.get("requires") {
        let valid_shape = requires
            .as_array()
            .is_some_and(|list| list.iter().all(|item| item.as_str().is_some_and(valid_capability_id)));
        if !valid_shape {
            errors.push(format!("{where_}.requires must be a list of capability ids like \"search@1\""));
        } else {
            for key in requires.as_array().into_iter().flatten().filter_map(Value::as_str) {
                if key.starts_with("x.") {
                    errors.push(format!(
                        "{where_}.requires \"{key}\": a custom capability is another mod's, not the host's to provide"
                    ));
                } else if !host_implements_capability(key) {
                    errors.push(format!("{where_}.requires \"{key}\": this host does not implement it"));
                }
            }
        }
    }
    for (field, label) in [
        ("keepForMatching", "keepForMatching"),
        ("selfSignedUserServers", "selfSignedUserServers"),
        ("offByDefault", "offByDefault"),
    ] {
        if object.get(field).is_some_and(|value| !value.is_boolean()) {
            errors.push(format!("{where_}.{label} must be true or false"));
        }
    }
    if let Some(notice) = object.get("enableNotice")
        && !valid_source_notice(notice)
    {
        errors.push(format!("{where_}.enableNotice must be a string of at most 300 characters, or one per language"));
    }
    if let Some(claims) = object.get("claims") {
        validate_claims(claims, where_, errors);
    }
    for field in ["certificateExceptions", "lyricRelayHosts"] {
        if let Some(list) = object.get(field) {
            let valid = list
                .as_array()
                .is_some_and(|items| items.iter().all(|item| item.as_str().is_some_and(valid_host_name)));
            if !valid {
                errors.push(format!("{where_}.{field} must be a list of host names"));
            }
        }
    }
}

fn validate_claims(claims: &Value, where_: &str, errors: &mut Vec<String>) {
    let Some(object) = claims.as_object() else {
        errors.push(format!("{where_}.claims must be an object"));
        return;
    };
    if !object.get("id").and_then(Value::as_str).is_some_and(valid_source_id) {
        errors.push(format!("{where_}.claims.id must be the short source id it takes over"));
    }
    for (field, valid, label) in [
        ("storeKeys", valid_store_key as fn(&str) -> bool, "a store key"),
        ("partitions", valid_partition as fn(&str) -> bool, "a session partition name"),
        ("userDataDirs", valid_folder_name as fn(&str) -> bool, "a folder name under userData"),
        ("legacyCacheDirs", valid_folder_name as fn(&str) -> bool, "a folder name under the media cache folder"),
    ] {
        let Some(list) = object.get(field) else { continue };
        let valid_list = list.as_array().is_some_and(|items| items.iter().all(|item| item.as_str().is_some_and(valid)));
        if !valid_list {
            errors.push(format!("{where_}.claims.{field} must be a list where each entry is {label}"));
        } else {
            let values: Vec<&str> = list.as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            if values.iter().collect::<BTreeSet<_>>().len() != values.len() {
                errors.push(format!("{where_}.claims.{field} lists an entry twice"));
            }
        }
    }
}

fn parse_sources(value: Option<&Value>) -> Option<Vec<SourceDeclaration>> {
    let sources = value?.as_array()?;
    let parsed = sources
        .iter()
        .filter_map(Value::as_object)
        .map(|source| SourceDeclaration {
            id: source.get("id").and_then(Value::as_str).unwrap_or_default().to_owned(),
            name: source.get("name").and_then(localized_text),
            requires: string_list_value(source.get("requires")),
            keep_for_matching: source.get("keepForMatching").and_then(Value::as_bool),
            off_by_default: source.get("offByDefault").and_then(Value::as_bool),
            enable_notice: source.get("enableNotice").and_then(localized_text),
            claims: source.get("claims").and_then(parse_claims),
            certificate_exceptions: string_list_value(source.get("certificateExceptions")),
            lyric_relay_hosts: string_list_value(source.get("lyricRelayHosts")),
            self_signed_user_servers: source.get("selfSignedUserServers").and_then(Value::as_bool),
        })
        .collect();
    Some(parsed)
}

fn parse_claims(value: &Value) -> Option<SourceClaims> {
    let object = value.as_object()?;
    Some(SourceClaims {
        id: object.get("id").and_then(Value::as_str).unwrap_or_default().to_owned(),
        store_keys: string_list_value(object.get("storeKeys")),
        partitions: string_list_value(object.get("partitions")),
        user_data_dirs: string_list_value(object.get("userDataDirs")),
        legacy_cache_dirs: string_list_value(object.get("legacyCacheDirs")),
    })
}

fn localized_text(value: &Value) -> Option<LocalizedText> {
    if let Some(text) = value.as_str() {
        return Some(LocalizedText::Text(text.to_owned()));
    }
    let object = value.as_object()?;
    let locales = object
        .iter()
        .filter_map(|(language, text)| text.as_str().map(|text| (language.clone(), text.to_owned())))
        .collect::<BTreeMap<_, _>>();
    if locales.is_empty() { None } else { Some(LocalizedText::Locales(locales)) }
}

fn parse_contexts(value: Option<&Value>) -> Vec<ClientContext> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(|context| match context {
            "main" => Some(ClientContext::Main),
            "export" => Some(ClientContext::Export),
            _ => None,
        })
        .collect()
}

pub fn parse_dependency(raw: &str) -> Result<Dependency, String> {
    if raw.trim().is_empty() {
        return Err(format!("invalid dependency entry \"{raw}\""));
    }
    let trimmed = raw.trim();
    let Some(at) = trimmed.rfind('@').filter(|at| *at > 0) else {
        return Ok(Dependency { id: trimmed.to_owned(), range: None });
    };
    let id = trimmed.get(..at).unwrap_or_default().trim();
    let range = trimmed.get(at + 1..).unwrap_or_default().trim();
    if !valid_mod_id(id) {
        return Err(format!("invalid dependency id in \"{raw}\""));
    }
    if range != "*" && !valid_caret_range(range) {
        return Err(format!("unsupported version range \"{range}\" in \"{raw}\""));
    }
    Ok(Dependency { id: id.to_owned(), range: Some(range.to_owned()) })
}

pub fn satisfies_range(version: &str, range: Option<&str>) -> bool {
    let Some(range) = range.filter(|range| !range.is_empty() && *range != "*") else { return true };
    let Some(version) = parse_version(version) else { return false };
    let Some(bound) = range.strip_prefix('^').and_then(parse_version) else { return false };
    version >= bound && version.major == bound.major
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostRangeClass {
    Ok,
    TooOld,
    Expired,
    Invalid,
}

pub fn satisfies_host_range(host_version: &str, range: &str) -> bool {
    classify_host_range(host_version, range) == HostRangeClass::Ok
}

pub fn classify_host_range(host_version: &str, range: &str) -> HostRangeClass {
    let Some(comparators) = parse_host_range(range) else { return HostRangeClass::Invalid };
    let Some(host) = parse_host_version(host_version) else { return HostRangeClass::Invalid };
    let mut expired = false;
    for (operator, bound) in comparators {
        match operator {
            ">=" => {
                if host < bound {
                    return HostRangeClass::TooOld;
                }
            }
            ">" => {
                if host <= bound {
                    return HostRangeClass::TooOld;
                }
            }
            "<=" => {
                if host > bound {
                    expired = true;
                }
            }
            "<" => {
                if host >= bound {
                    expired = true;
                }
            }
            "^" => {
                if host < bound {
                    return HostRangeClass::TooOld;
                }
                if host.major != bound.major {
                    expired = true;
                }
            }
            "=" => {
                if host < bound {
                    return HostRangeClass::TooOld;
                }
                if host > bound {
                    expired = true;
                }
            }
            _ => return HostRangeClass::Invalid,
        }
    }
    if expired { HostRangeClass::Expired } else { HostRangeClass::Ok }
}

pub fn parse_host_range(range: &str) -> Option<Vec<(&'static str, Version)>> {
    let trimmed = range.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed == "*" {
        return Some(Vec::new());
    }
    trimmed
        .split_whitespace()
        .map(|token| {
            let operators = [">=", "<=", ">", "<", "=", "^"];
            let (operator, version_text) = operators
                .iter()
                .find_map(|operator| token.strip_prefix(operator).map(|version| (*operator, version)))
                .unwrap_or(("=", token));
            parse_version(version_text).map(|version| (operator, version))
        })
        .collect()
}

fn parse_version(version: &str) -> Option<Version> {
    let mut parts = version.trim().split('.');
    let parse_part = |part: Option<&str>| {
        let part = part?;
        if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        part.parse().ok()
    };
    let major = parse_part(parts.next())?;
    let minor = parse_part(parts.next())?;
    let patch = parse_part(parts.next())?;
    if parts.next().is_some() { None } else { Some(Version { major, minor, patch }) }
}

fn parse_host_version(version: &str) -> Option<Version> {
    let trimmed = version.trim();
    let base = trimmed.split_once(['-', '+']).map(|(base, _)| base).unwrap_or(trimmed);
    parse_version(base)
}

fn valid_caret_range(range: &str) -> bool {
    range.strip_prefix('^').is_some_and(|version| parse_version(version).is_some())
}

fn string_field(object: &serde_json::Map<String, Value>, field: &str) -> Option<String> {
    object.get(field).and_then(Value::as_str).map(str::to_owned)
}

fn nullable_string_field(object: &serde_json::Map<String, Value>, field: &str) -> Option<String> {
    object.get(field).filter(|value| !value.is_null()).and_then(Value::as_str).map(str::to_owned)
}

fn string_list_field(object: &serde_json::Map<String, Value>, field: &str) -> Vec<String> {
    string_list_value(object.get(field))
}

fn string_list_value(value: Option<&Value>) -> Vec<String> {
    value.and_then(Value::as_array).into_iter().flatten().filter_map(|item| item.as_str().map(str::to_owned)).collect()
}

fn valid_mod_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .enumerate()
            .all(|(index, byte)| byte.is_ascii_lowercase() || byte.is_ascii_digit() || (index > 0 && byte == b'-'))
}

fn valid_source_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .enumerate()
            .all(|(index, byte)| byte.is_ascii_alphanumeric() || (index > 0 && matches!(byte, b'_' | b'-')))
}

fn valid_secret_slot(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .enumerate()
            .all(|(index, byte)| byte.is_ascii_alphanumeric() || (index > 0 && matches!(byte, b'_' | b'.' | b'-')))
}

fn valid_native_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .enumerate()
            .all(|(index, byte)| byte.is_ascii_lowercase() || byte.is_ascii_digit() || (index > 0 && byte == b'-'))
}

fn valid_store_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 128
        && key.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b':' | b'-'))
}

fn valid_partition(partition: &str) -> bool {
    let name = partition.strip_prefix("persist:").unwrap_or(partition);
    !name.is_empty()
        && name.len() <= 64
        && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn valid_folder_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.bytes().enumerate().all(|(index, byte)| {
            byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-' || (index > 0 && byte == b'.')
        })
}

fn valid_host_name(host: &str) -> bool {
    if host.len() > 253 || !host.contains('.') {
        return false;
    }
    host.split('.').all(|part| {
        !part.is_empty()
            && part.len() <= 63
            && part.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
            && !part.starts_with('-')
            && !part.ends_with('-')
    })
}

fn valid_capability_id(key: &str) -> bool {
    key.len() <= 64
        && key.bytes().enumerate().all(|(index, byte)| {
            (index == 0 && byte.is_ascii_lowercase())
                || (index > 0
                    && (byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'@' | b'-')))
        })
}

fn host_implements_capability(key: &str) -> bool {
    let Some((name, version)) = key.rsplit_once('@') else { return false };
    let Ok(version) = version.parse::<u32>() else { return false };
    if version == 0 {
        return false;
    }
    SOURCE_CAPABILITIES.iter().any(|(capability, supported)| *capability == name && *supported == version)
}

fn valid_source_name(value: &Value) -> bool {
    valid_localized_text(value, 64)
}

fn valid_source_notice(value: &Value) -> bool {
    valid_localized_text(value, 300)
}

fn valid_localized_text(value: &Value, max: usize) -> bool {
    if let Some(text) = value.as_str() {
        return !text.trim().is_empty() && js_len(text) <= max;
    }
    let Some(object) = value.as_object() else { return false };
    !object.is_empty()
        && object.iter().all(|(language, text)| {
            valid_language_key(language)
                && text.as_str().is_some_and(|text| !text.trim().is_empty() && js_len(text) <= max)
        })
}

fn valid_language_key(language: &str) -> bool {
    (2..=16).contains(&language.len()) && language.bytes().all(|byte| byte.is_ascii_alphabetic() || byte == b'-')
}

fn safe_relative_path(path: &str) -> bool {
    !path.is_empty()
        && !path.contains("..")
        && !path.contains('\\')
        && !path.starts_with('/')
        && !path.as_bytes().get(1).is_some_and(|byte| *byte == b':')
}

fn is_https_origin(value: &str) -> bool {
    let Ok(url) = Url::parse(value) else { return false };
    url.scheme() == "https" && url.origin().ascii_serialization() == value
}

fn is_https_link(value: &str) -> bool {
    if value.len() > 512 {
        return false;
    }
    let Ok(url) = Url::parse(value) else { return false };
    url.scheme() == "https" && url.username().is_empty() && url.password().is_none()
}

fn parse_platform_permission(permission: &str) -> Option<(&str, &str)> {
    let rest = permission.strip_prefix("platform.")?;
    let (platform, access) = rest.rsplit_once('.')?;
    if matches!(access, "read" | "write") && !platform.is_empty() && !platform.contains('.') { Some((platform, access)) } else { None }
}

fn js_len(text: &str) -> usize {
    text.encode_utf16().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_fixture(path: &str) -> Result<String, Box<dyn std::error::Error>> {
        Ok(std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path))?)
    }

    #[test]
    fn parses_sample_manifest_identity() -> Result<(), Box<dyn std::error::Error>> {
        let text = read_fixture("fixtures/sample-beta-hello/mod.json")?;
        let manifest = parse_manifest(&text)?;
        assert_eq!(manifest.folium, 1);
        assert_eq!(manifest.id, "sample-beta-hello");
        assert_eq!(manifest.version, "1.0.0");
        assert_eq!(manifest.client.as_deref(), Some("client.mjs"));
        assert!(!manifest.is_source_mod());
        Ok(())
    }

    #[test]
    fn parses_folium2_source_manifest() -> Result<(), Box<dyn std::error::Error>> {
        let text = read_fixture("fixtures/manifests/netease.mod.json")?;
        let validation = validate_manifest(&text);
        assert_eq!(validation.errors, Vec::<String>::new());
        let manifest = validation.manifest.ok_or("manifest missing")?;
        assert!(manifest.is_source_mod());
        let sources = manifest.sources.as_ref().ok_or("sources missing")?;
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].id, "netease");
        assert_eq!(sources[0].requires.len(), 13);
        assert_eq!(sources[0].keep_for_matching, Some(true));
        assert_eq!(manifest.full_source_id("netease"), "folium.netease.netease");
        Ok(())
    }

    #[test]
    fn rejects_an_entryless_manifest() {
        let result = parse_manifest(r#"{"folium":1,"id":"x","name":"X","version":"1.0.0"}"#);
        assert!(result.is_err());
    }

    #[test]
    fn rejects_unimplemented_capability_and_export_context_for_sources() {
        let validation = validate_manifest(
            r#"{
                "folium":2,"id":"bad","name":"Bad","version":"1.0.0","client":"client.mjs",
                "contexts":["export"],
                "sources":[{"id":"bad","name":"Bad","requires":["search@2"]}]
            }"#,
        );
        assert!(validation.errors.iter().any(|error| error.contains("does not implement")));
        assert!(validation.errors.iter().any(|error| error.contains("export")));
    }

    #[test]
    fn maps_old_permissions_and_warns_for_unknown_fields() {
        let validation = validate_manifest(
            r#"{"folium":1,"id":"old","name":"Old","version":"1.0.0","client":"client.mjs","permissions":["runtime.playback"],"typo":true}"#,
        );
        let manifest = validation.manifest.as_ref().ok_or("manifest missing");
        assert!(manifest.is_ok_and(|manifest| manifest.permissions == vec!["playback.read"]));
        assert!(validation.warnings.iter().any(|warning| warning.contains("runtime.playback")));
        assert!(validation.warnings.iter().any(|warning| warning.contains("typo")));
    }

    #[test]
    fn dependency_ranges_follow_the_original_caret_rule() {
        assert!(satisfies_range("1.2.3", Some("^1.0.0")));
        assert!(satisfies_range("1.9.9", Some("^1.0.0")));
        assert!(!satisfies_range("2.0.0", Some("^1.0.0")));
        assert!(!satisfies_range("0.9.0", Some("^1.0.0")));
        assert!(satisfies_range("anything", None));
        assert!(satisfies_range("anything", Some("*")));
    }

    #[test]
    fn host_ranges_classify_too_old_and_expired() {
        assert_eq!(classify_host_range("0.7.29", ">=0.7.0 <0.8.0"), HostRangeClass::Ok);
        assert_eq!(classify_host_range("0.6.9", ">=0.7.0 <0.8.0"), HostRangeClass::TooOld);
        assert_eq!(classify_host_range("0.8.0", ">=0.7.0 <0.8.0"), HostRangeClass::Expired);
        assert!(satisfies_host_range("0.7.29-alpha.1795177495", ">=0.7.0 <0.8.0"));
    }
}
