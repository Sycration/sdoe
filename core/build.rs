//! Compresses the fonts of the exported documents (`fonts/`) into the
//! build directory, from where the library includes them.

fn main() {
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    for name in ["LiberationSans-Regular", "LiberationSans-Bold", "LiberationMono-Regular"] {
        let src = format!("fonts/{name}.ttf");
        println!("cargo:rerun-if-changed={src}");
        let data = std::fs::read(&src).unwrap_or_else(|e| panic!("{src}: {e}"));
        std::fs::write(out.join(format!("{name}.ttf.z")), miniz_oxide::deflate::compress_to_vec(&data, 10)).expect("write compressed font");
    }
    println!("cargo:rerun-if-changed=build.rs");
}
