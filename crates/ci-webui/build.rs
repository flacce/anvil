use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use brotli::enc::BrotliEncoderParams;
use flate2::write::GzEncoder;
use flate2::Compression;
use sha2::{Digest, Sha256};

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let dist_dir = manifest_dir.join("dist");
    let assets_dir = if dist_dir.is_dir() && dist_dir.join("index.html").is_file() {
        dist_dir
    } else {
        manifest_dir.join("assets")
    };
    let embedded_dir = out_dir.join("embedded");

    println!("cargo::rerun-if-changed={}", manifest_dir.join("dist").display());
    println!("cargo::rerun-if-changed={}", manifest_dir.join("assets").display());

    if embedded_dir.exists() {
        fs::remove_dir_all(&embedded_dir).expect("clean embedded dir");
    }
    fs::create_dir_all(&embedded_dir).expect("create embedded dir");

    let mut files = Vec::new();
    if assets_dir.exists() {
        collect_files(&assets_dir, &mut files);
    }
    files.sort();

    let mut generated = String::from("pub static ASSETS: &[EmbeddedAsset] = &[\n");

    for (idx, file_path) in files.iter().enumerate() {
        println!("cargo::rerun-if-changed={}", file_path.display());

        let rel = file_path.strip_prefix(&assets_dir).expect("strip assets prefix");
        let web_path = format!(
            "/{}",
            rel.components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/")
        );

        let raw = fs::read(file_path).expect("read asset file");
        let mut br_buf = Vec::new();
        {
            let params = BrotliEncoderParams {
                quality: 6,
                lgwin: 22,
                ..Default::default()
            };
            let mut cursor = std::io::Cursor::new(&raw);
            brotli::BrotliCompress(&mut cursor, &mut br_buf, &params).expect("brotli compress");
        }

        let mut gz_buf = Vec::new();
        {
            let mut encoder = GzEncoder::new(&mut gz_buf, Compression::default());
            encoder.write_all(&raw).expect("gzip write");
            encoder.finish().expect("gzip finish");
        }

        let etag = format!("\"{}\"", hex::encode(Sha256::digest(&raw)));
        let content_type = guess_content_type(file_path);

        let raw_file = embedded_dir.join(format!("asset_{idx}.raw"));
        let br_file = embedded_dir.join(format!("asset_{idx}.br"));
        let gz_file = embedded_dir.join(format!("asset_{idx}.gz"));
        fs::write(&raw_file, &raw).expect("write raw");
        fs::write(&br_file, &br_buf).expect("write br");
        fs::write(&gz_file, &gz_buf).expect("write gz");

        generated.push_str(&format!(
            "    EmbeddedAsset {{\n\
             \x20       path: {web_path:?},\n\
             \x20       content_type: {content_type:?},\n\
             \x20       etag: {etag:?},\n\
             \x20       raw: include_bytes!({raw_path:?}),\n\
             \x20       br: include_bytes!({br_path:?}),\n\
             \x20       gz: include_bytes!({gz_path:?}),\n\
             \x20   }},\n",
            raw_path = raw_file.to_string_lossy(),
            br_path = br_file.to_string_lossy(),
            gz_path = gz_file.to_string_lossy(),
        ));
    }

    generated.push_str("];\n");
    fs::write(out_dir.join("generated_assets.rs"), generated).expect("write generated_assets.rs");
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read assets dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            collect_files(&path, out);
        } else if path.is_file() {
            out.push(path);
        }
    }
}

fn guess_content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("html") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js") => "application/javascript; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    }
}
