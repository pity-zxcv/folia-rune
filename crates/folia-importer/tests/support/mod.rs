//! Synthetic Electron-profile fixture writer for importer tests.
//!
//! The fixtures model the on-disk shapes validated against a real Electron profile:
//! Chrome Local Storage in a LevelDB write-ahead log and Chromium IndexedDB records encoded with
//! the key prefix / IDBKey / Blink-V8 structured-clone formats. No real user data is used.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use serde_json::Value;

const LOG_BLOCK: usize = 32 * 1024;
const LOG_HEADER: usize = 7;
const CRC_MASK_DELTA: u32 = 0xa282_ead8;

pub fn write_varint(mut value: u64, out: &mut Vec<u8>) {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if value == 0 {
            break;
        }
    }
}

fn varint(value: u64) -> Vec<u8> {
    let mut out = Vec::new();
    write_varint(value, &mut out);
    out
}

fn encode_idb_string_raw(value: &str, out: &mut Vec<u8>) {
    let units: Vec<u16> = value.encode_utf16().collect();
    write_varint(units.len() as u64, out);
    for unit in units {
        out.extend_from_slice(&unit.to_be_bytes());
    }
}

fn encode_idb_key_string(value: &str) -> Vec<u8> {
    let mut out = vec![0x01];
    encode_idb_string_raw(value, &mut out);
    out
}

pub fn encode_idb_key_array(items: &[&str]) -> Vec<u8> {
    let mut out = vec![0x04];
    write_varint(items.len() as u64, &mut out);
    for item in items {
        out.extend_from_slice(&encode_idb_key_string(item));
    }
    out
}

fn utf16be(value: &str) -> Vec<u8> {
    value.encode_utf16().flat_map(|unit| unit.to_be_bytes()).collect()
}

fn crc32c_of(bytes: &[u8]) -> u32 {
    crc32c::crc32c(bytes)
}

fn masked_crc(record_type: u8, data: &[u8]) -> u32 {
    let mut bytes = Vec::with_capacity(1 + data.len());
    bytes.push(record_type);
    bytes.extend_from_slice(data);
    crc32c_of(&bytes).rotate_left(17).wrapping_add(CRC_MASK_DELTA)
}

fn write_log_record(out: &mut Vec<u8>, data: &[u8]) {
    let mut offset = 0usize;
    let mut first = true;
    while offset < data.len() || (data.is_empty() && first) {
        let remaining_in_block = LOG_BLOCK - (out.len() % LOG_BLOCK);
        if remaining_in_block < LOG_HEADER {
            out.resize(out.len() + remaining_in_block, 0);
        }
        let available = LOG_BLOCK - (out.len() % LOG_BLOCK) - LOG_HEADER;
        let chunk_len = available.min(data.len() - offset);
        let last = offset + chunk_len >= data.len();
        let record_type = if first && last {
            1
        } else if first {
            2
        } else if last {
            4
        } else {
            3
        };
        let chunk = &data[offset..offset + chunk_len];
        let crc = masked_crc(record_type, chunk);
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(chunk_len as u16).to_le_bytes());
        out.push(record_type);
        out.extend_from_slice(chunk);
        offset += chunk_len;
        first = false;
        if chunk_len == 0 && data.is_empty() {
            break;
        }
    }
}

fn write_batch(path: &Path, ops: &[(Vec<u8>, Option<Vec<u8>>)]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut batch = Vec::new();
    batch.extend_from_slice(&1u64.to_le_bytes());
    batch.extend_from_slice(&(ops.len() as u32).to_le_bytes());
    for (key, value) in ops {
        match value {
            Some(value) => {
                batch.push(1);
                batch.extend_from_slice(&varint(key.len() as u64));
                batch.extend_from_slice(key);
                batch.extend_from_slice(&varint(value.len() as u64));
                batch.extend_from_slice(value);
            }
            None => {
                batch.push(0);
                batch.extend_from_slice(&varint(key.len() as u64));
                batch.extend_from_slice(key);
            }
        }
    }
    let mut log = Vec::new();
    write_log_record(&mut log, &batch);
    fs::write(path, log)
}

fn prefixed_string(value: &str) -> Vec<u8> {
    if value.chars().all(|ch| (ch as u32) <= 0xff) {
        let mut out = vec![1u8];
        out.extend(value.chars().map(|ch| ch as u8));
        out
    } else {
        let mut out = vec![0u8];
        for unit in value.encode_utf16() {
            out.extend_from_slice(&unit.to_le_bytes());
        }
        out
    }
}

#[derive(Debug, Clone)]
pub enum LsOp<'a> {
    Put(&'a str, &'a str),
    Delete(&'a str),
}

pub fn write_local_storage(profile_dir: &Path, origin: &str, ops: &[LsOp<'_>]) -> io::Result<()> {
    let mut batch_ops = Vec::new();
    for op in ops {
        let (key, value) = match op {
            LsOp::Put(key, value) => (*key, Some(prefixed_string(value))),
            LsOp::Delete(key) => (*key, None),
        };
        let mut full_key = vec![b'_'];
        full_key.extend_from_slice(origin.as_bytes());
        full_key.push(0);
        full_key.extend_from_slice(&prefixed_string(key));
        batch_ops.push((full_key, value));
    }
    write_batch(&profile_dir.join("Local Storage").join("leveldb").join("000003.log"), &batch_ops)
}

pub fn write_local_storage_values(profile_dir: &Path, origin: &str, values: &[(&str, &str)]) -> io::Result<()> {
    let ops: Vec<LsOp<'_>> = values.iter().map(|(key, value)| LsOp::Put(key, value)).collect();
    write_local_storage(profile_dir, origin, &ops)
}

#[derive(Debug, Clone)]
enum V8Encoded {
    Null,
    Bool(bool),
    Number(f64),
    Integer(i64),
    String(String),
    Array(Vec<V8Encoded>),
    Object(Vec<(String, V8Encoded)>),
}

fn encode_v8(value: &Value) -> V8Encoded {
    match value {
        Value::Null => V8Encoded::Null,
        Value::Bool(flag) => V8Encoded::Bool(*flag),
        Value::Number(number) => {
            if let Some(integer) = number.as_i64() {
                if (i32::MIN as i64..=i32::MAX as i64).contains(&integer) {
                    V8Encoded::Integer(integer)
                } else {
                    V8Encoded::Number(integer as f64)
                }
            } else {
                V8Encoded::Number(number.as_f64().unwrap_or(0.0))
            }
        }
        Value::String(text) => V8Encoded::String(text.clone()),
        Value::Array(items) => V8Encoded::Array(items.iter().map(encode_v8).collect()),
        Value::Object(map) => V8Encoded::Object(map.iter().map(|(key, value)| (key.clone(), encode_v8(value))).collect()),
    }
}

fn write_v8_string(value: &str, out: &mut Vec<u8>) {
    if value.chars().all(|ch| (ch as u32) <= 0xff) {
        out.push(b'"');
        let bytes: Vec<u8> = value.chars().map(|ch| ch as u8).collect();
        write_varint(bytes.len() as u64, out);
        out.extend_from_slice(&bytes);
    } else {
        out.push(b'c');
        let units: Vec<u16> = value.encode_utf16().collect();
        write_varint((units.len() * 2) as u64, out);
        for unit in units {
            out.extend_from_slice(&unit.to_le_bytes());
        }
    }
}

fn write_v8_value(value: &V8Encoded, out: &mut Vec<u8>) {
    match value {
        V8Encoded::Null => out.push(b'0'),
        V8Encoded::Bool(true) => out.push(b'T'),
        V8Encoded::Bool(false) => out.push(b'F'),
        V8Encoded::Integer(number) => {
            out.push(b'I');
            let zigzag = ((*number << 1) ^ (*number >> 63)) as u64;
            write_varint(zigzag, out);
        }
        V8Encoded::Number(number) => {
            out.push(b'N');
            out.extend_from_slice(&number.to_le_bytes());
        }
        V8Encoded::String(text) => write_v8_string(text, out),
        V8Encoded::Array(items) => {
            out.push(b'A');
            write_varint(items.len() as u64, out);
            for item in items {
                write_v8_value(item, out);
            }
            out.push(b'$');
            write_varint(0, out);
            write_varint(items.len() as u64, out);
        }
        V8Encoded::Object(pairs) => {
            out.push(b'o');
            for (key, value) in pairs {
                write_v8_string(key, out);
                write_v8_value(value, out);
            }
            out.push(b'{');
            write_varint(pairs.len() as u64, out);
        }
    }
}

fn blink_v8_blob(value: &Value) -> Vec<u8> {
    let mut out = vec![0xff, 0x01, 0xff]; // Blink envelope, version 1, then V8 stream
    write_varint(15, &mut out); // V8 structured-clone version
    let encoded = encode_v8(value);
    write_v8_value(&encoded, &mut out);
    out
}

#[derive(Debug, Clone)]
pub enum IdbKeySpec {
    Str(String),
    Array(Vec<String>),
}

impl IdbKeySpec {
    fn encode(&self) -> Vec<u8> {
        match self {
            IdbKeySpec::Str(value) => encode_idb_key_string(value),
            IdbKeySpec::Array(items) => {
                let refs: Vec<&str> = items.iter().map(String::as_str).collect();
                encode_idb_key_array(&refs)
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct IdbStoreFixture {
    pub name: String,
    pub id: u64,
    pub rows: Vec<(IdbKeySpec, Value)>,
}

impl IdbStoreFixture {
    pub fn new(name: &str, id: u64) -> Self {
        Self { name: name.to_owned(), id, rows: Vec::new() }
    }

    pub fn put(mut self, key: IdbKeySpec, value: Value) -> Self {
        self.rows.push((key, value));
        self
    }
}

#[derive(Debug, Clone)]
pub struct IdbDbFixture {
    pub name: String,
    pub id: u64,
    pub stores: Vec<IdbStoreFixture>,
}

impl IdbDbFixture {
    pub fn new(name: &str, id: u64) -> Self {
        Self { name: name.to_owned(), id, stores: Vec::new() }
    }

    pub fn store(mut self, store: IdbStoreFixture) -> Self {
        self.stores.push(store);
        self
    }
}

fn prefix_bytes(db: u8, os: u8, index: u8) -> Vec<u8> {
    vec![0x00, db, os, index]
}

pub fn write_indexeddb(profile_dir: &Path, origin: &str, dbs: &[IdbDbFixture]) -> io::Result<()> {
    let mut ops: Vec<(Vec<u8>, Option<Vec<u8>>)> = Vec::new();
    for db in dbs {
        // Global (origin, database name) -> database id index.
        let mut db_key = prefix_bytes(0, 0, 0);
        db_key.push(201);
        encode_idb_string_raw(origin, &mut db_key);
        encode_idb_string_raw(&db.name, &mut db_key);
        ops.push((db_key, Some(db.id.to_le_bytes().to_vec())));
        for store in &db.stores {
            // Object store metadata: KeyPrefix(db,0,0) + 50 + varint(os_id) + 0 -> UTF-16BE name.
            let mut meta_key = prefix_bytes(db.id as u8, 0, 0);
            meta_key.push(50);
            write_varint(store.id, &mut meta_key);
            meta_key.push(0);
            ops.push((meta_key, Some(utf16be(&store.name))));
            for (key, value) in &store.rows {
                let mut record_key = prefix_bytes(db.id as u8, store.id as u8, 1);
                record_key.extend_from_slice(&key.encode());
                let mut record_value = vec![0x00]; // wrapper-version varint
                record_value.extend_from_slice(&blink_v8_blob(value));
                ops.push((record_key, Some(record_value)));
            }
        }
    }
    write_batch(&profile_dir.join("IndexedDB").join("http_localhost_3000.indexeddb.leveldb").join("000003.log"), &ops)
}

pub fn read_json<T: serde::de::DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap()
}

pub fn btree_strings(values: &[(&str, &str)]) -> BTreeMap<String, String> {
    values.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())).collect()
}
