use std::{env, path::PathBuf, process::Command};

// With feature "cuda", build the CUDA C++ static library in cuda/ with CMake
// and link it. Without the feature nothing native is built.
fn main() {
    println!("cargo:rerun-if-env-changed=CUDA_HOME");
    println!("cargo:rerun-if-changed=cuda");
    if env::var_os("CARGO_FEATURE_CUDA").is_none() {
        return;
    }
    let toolkit = env::var("CUDA_HOME").unwrap_or_else(|_| "/usr/local/cuda".into());
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("cuda");
    let configured = Command::new("cmake")
        .args(["-S", "cuda", "-B"])
        .arg(&output)
        .arg("-DCMAKE_BUILD_TYPE=Release")
        .arg(format!("-DCMAKE_CUDA_COMPILER={toolkit}/bin/nvcc"))
        .status()
        .expect("CMake is required for the cuda feature");
    assert!(configured.success(), "CUDA C++ configuration failed");
    let built = Command::new("cmake")
        .arg("--build")
        .arg(&output)
        .args(["--parallel", "2"])
        .status()
        .expect("CMake build");
    assert!(built.success(), "CUDA C++ build failed");
    println!("cargo:rustc-link-search=native={}", output.display());
    println!("cargo:rustc-link-search=native={toolkit}/lib64");
    for lib in ["static=claw_wsp_cuda", "dylib=cudart", "dylib=stdc++"] {
        println!("cargo:rustc-link-lib={lib}");
    }
    println!("cargo:rustc-link-arg=-Wl,-rpath,{toolkit}/lib64");
}
