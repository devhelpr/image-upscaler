use std::path::PathBuf;

#[test]
fn onnx_cpu_models_present() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/models");
    assert!(
        root.join("realesrgan-x4plus.onnx").is_file(),
        "missing realesrgan-x4plus.onnx — run npm run setup:runtime"
    );
    assert!(
        root.join("realesrgan-x4plus-anime.onnx").is_file(),
        "missing realesrgan-x4plus-anime.onnx — run npm run setup:runtime"
    );
}
