use std::{env, path::PathBuf, process::Command};

/// Build the CUDA C++ static library in `native/` with CMake and link it.
///
/// `CUDA_HOME` selects the toolkit (default `/usr/local/cuda`), and
/// `CLAW_CUDA_ARCHITECTURES` the target (default `86-real`).
fn main() {
    println!("cargo:rerun-if-env-changed=CUDA_HOME");
    println!("cargo:rerun-if-env-changed=CLAW_CUDA_ARCHITECTURES");
    println!("cargo:rerun-if-changed=native");
    let toolkit = env::var("CUDA_HOME").unwrap_or_else(|_| "/usr/local/cuda".into());
    let architectures = env::var("CLAW_CUDA_ARCHITECTURES").unwrap_or_else(|_| "86-real".into());
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("native");
    let configured = Command::new("cmake")
        .args(["-S", "native", "-B"])
        .arg(&output)
        .arg("-DCMAKE_BUILD_TYPE=Release")
        .arg(format!("-DCMAKE_CUDA_COMPILER={toolkit}/bin/nvcc"))
        .arg(format!("-DCLAW_CUDA_ARCHITECTURES={architectures}"))
        .status()
        .expect("CMake is required to build claw-cuda");
    assert!(configured.success(), "CUDA C++ configuration failed");
    let built = Command::new("cmake")
        .arg("--build")
        .arg(&output)
        .args(["--parallel", "3"])
        .status()
        .expect("CMake build");
    assert!(built.success(), "CUDA C++ build failed");
    println!("cargo:rustc-link-search=native={}", output.display());
    println!("cargo:rustc-link-search=native={toolkit}/lib64");
    for library in [
        "static=claw_cuda",
        "dylib=cublas",
        "dylib=cudart",
        "dylib=stdc++",
    ] {
        println!("cargo:rustc-link-lib={library}");
    }
    // Dependents read this as DEP_CLAW_CUDA_LIBRARY_PATH to set their run path.
    println!("cargo:library_path={toolkit}/lib64");
    println!("cargo:rustc-link-arg=-Wl,-rpath,{toolkit}/lib64");
}
