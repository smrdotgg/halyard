//! Gives the Windows program its icon and version.

fn main() {
    println!("cargo:rerun-if-changed=../../assets/halyard.ico");
    #[cfg(windows)]
    {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("../../assets/halyard.ico").set("ProductName", "Halyard").set("FileDescription", "Halyard");
        r.compile().expect("the Windows resources compile");
    }
}
