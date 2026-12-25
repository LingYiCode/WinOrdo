fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/winordo.rc");
        println!("cargo:rerun-if-changed=assets/winordo.ico");
        embed_resource::compile(
            "assets/winordo.rc",
            embed_resource::ParamsIncludeDirs(["assets"]),
        )
        .manifest_required()
        .expect("Unable to embed WinOrdo resources");
    }
}
