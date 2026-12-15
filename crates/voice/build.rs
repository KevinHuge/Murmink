use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=MLX_C_DIR");
    println!("cargo:rerun-if-env-changed=MLX_DIR");

    if std::env::var_os("CARGO_FEATURE_MLX").is_none() {
        return;
    }

    let mut lib_dirs = Vec::new();
    for env_key in ["MLX_C_DIR", "MLX_DIR"] {
        if let Ok(val) = std::env::var(env_key) {
            let p = PathBuf::from(val);
            if p.join("lib").is_dir() {
                lib_dirs.push(p.join("lib"));
            } else if p.is_dir() {
                lib_dirs.push(p);
            }
        }
    }
    for candidate in [
        "/opt/homebrew/opt/mlx-c/lib",
        "/opt/homebrew/opt/mlx/lib",
        "/usr/local/opt/mlx-c/lib",
        "/usr/local/opt/mlx/lib",
    ] {
        let p = PathBuf::from(candidate);
        if p.is_dir() && !lib_dirs.contains(&p) {
            lib_dirs.push(p);
        }
    }

    for dir in &lib_dirs {
        println!("cargo:rustc-link-search=native={}", dir.display());
    }
    println!("cargo:rustc-link-lib=dylib=mlxc");
    println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path");
    for dir in &lib_dirs {
        println!("cargo:rustc-link-arg=-Wl,-rpath,{}", dir.display());
    }
}
