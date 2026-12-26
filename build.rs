fn main() {
    #[cfg(target_os = "windows")]
    {
        println!("cargo:rerun-if-changed=assets/rustman.rc");
        println!("cargo:rerun-if-changed=assets/rustman.ico");
        embed_resource::compile("assets/rustman.rc", embed_resource::NONE)
            .manifest_required()
            .expect("failed to compile Windows icon resource");
    }
}
