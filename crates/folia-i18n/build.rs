// Generates the Traditional Chinese locale from zh-CN and compiles every locale into static lookup maps.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::{env, fs, io};

use zhconv::{Variant, zhconv};

fn main() -> io::Result<()> {
    for locale in ["en.toml", "zh-CN.toml", "in.toml", "vi.toml", "ja.toml"] {
        println!("cargo::rerun-if-changed=locales/{locale}");
    }

    let out_dir = env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("OUT_DIR is not set"))?;
    let simplified = fs::read_to_string("locales/zh-CN.toml")?;
    let traditional = zhconv(&simplified, Variant::ZhTW);
    fs::write(PathBuf::from(&out_dir).join("zh-TW.toml"), &traditional)?;

    let mut generated = String::new();
    write_locale(&mut generated, "EN", &fs::read_to_string("locales/en.toml")?)?;
    write_locale(&mut generated, "ZH_CN", &simplified)?;
    write_locale(&mut generated, "ZH_TW", &traditional)?;
    write_locale(&mut generated, "IN", &fs::read_to_string("locales/in.toml")?)?;
    write_locale(&mut generated, "VI", &fs::read_to_string("locales/vi.toml")?)?;
    write_locale(&mut generated, "JA", &fs::read_to_string("locales/ja.toml")?)?;
    fs::write(PathBuf::from(out_dir).join("locales.rs"), generated)
}

fn write_locale(output: &mut String, name: &str, source: &str) -> io::Result<()> {
    let strings = flattened(source)?;
    let mut map = phf_codegen::Map::new();
    for (key, value) in strings {
        let value = format!("{value:?}");
        map.entry(key, value);
    }
    writeln!(output, "pub(crate) static {name}: phf::Map<&'static str, &'static str> = {};", map.build())
        .map_err(io::Error::other)
}

fn flattened(source: &str) -> io::Result<BTreeMap<String, String>> {
    let table: toml::Table = toml::from_str(source).map_err(io::Error::other)?;
    let mut strings = BTreeMap::new();
    flatten(&table, "", &mut strings);
    Ok(strings)
}

fn flatten(table: &toml::Table, prefix: &str, out: &mut BTreeMap<String, String>) {
    for (key, value) in table {
        let path = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
        match value {
            toml::Value::Table(child) => flatten(child, &path, out),
            toml::Value::String(text) => {
                out.insert(path, text.clone());
            }
            other => {
                out.insert(path, other.to_string());
            }
        }
    }
}
