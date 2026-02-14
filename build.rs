use glib_build_tools::compile_resources;

fn main() {
    compile_resources(
        &["resources"],
        "resources/gsubtitler.gresource.xml",
        "gsubtitler.gresource",
    );

    println!("cargo:rerun-if-changed=resources/");
}
