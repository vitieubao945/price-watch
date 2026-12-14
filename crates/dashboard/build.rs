//! Đọc cấu hình dashboard từ `.env` ở gốc repo lúc build (xem `.env.example`).
//! Biến đã có trong môi trường được ưu tiên hơn `.env`.

const KEYS: [&str; 2] = ["PRICEWATCH_GITHUB_REPO", "PRICEWATCH_GITHUB_TOKEN"];

fn main() {
    let env_file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.env");
    println!("cargo:rerun-if-changed={}", env_file.display());
    let from_file: Vec<(String, String)> = dotenvy::from_path_iter(&env_file)
        .map(|it| it.filter_map(Result::ok).collect())
        .unwrap_or_default();
    for key in KEYS {
        println!("cargo:rerun-if-env-changed={key}");
        let value = std::env::var(key)
            .ok()
            .or_else(|| {
                from_file
                    .iter()
                    .find(|(k, _)| k == key)
                    .map(|(_, v)| v.clone())
            })
            .unwrap_or_default();
        println!("cargo:rustc-env={key}={}", value.trim());
    }
}
