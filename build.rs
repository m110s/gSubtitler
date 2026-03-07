use glib_build_tools::compile_resources;

fn main() {
    // Link OpenGL for mpv rendering
    println!("cargo:rustc-link-lib=GL");

    compile_resources(
        &["resources"],
        "resources/gsubtitler.gresource.xml",
        "gsubtitler.gresource",
    );

    println!("cargo:rerun-if-changed=resources/");
}
