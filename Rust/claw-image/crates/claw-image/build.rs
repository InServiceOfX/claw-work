/// Find the CUDA libraries at run time in the toolkit used for the build.
fn main() {
    if let Ok(path) = std::env::var("DEP_CLAW_CUDA_LIBRARY_PATH") {
        println!("cargo:rustc-link-arg=-Wl,-rpath,{path}");
    }
}
