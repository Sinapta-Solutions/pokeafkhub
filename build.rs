fn main() {
    println!("cargo:rerun-if-env-changed=POKEAFK_WEBKIT_LIB");
    if let Some(path) = std::env::var_os("POKEAFK_WEBKIT_LIB")
        && let Some(path) = path.to_str()
    {
        println!("cargo:rustc-link-arg=-Wl,--disable-new-dtags,-rpath,{path}");
    }
}
