use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=KAIRUX_ANDROID_APP_RS");
    let source = match env::var("KAIRUX_ANDROID_APP_RS") {
        Ok(app) => {
            println!("cargo:rerun-if-changed={app}");
            format!("#[path = {app:?}]\nmod project_app;\ntype HostApp = project_app::App;\n")
        }
        Err(env::VarError::NotPresent) => "type HostApp = kairux::gallery::GalleryApp;\n".into(),
        Err(error) => panic!("ruta de app.rs inválida: {error}"),
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo define OUT_DIR"));
    fs::write(out.join("host_app.rs"), source).expect("escribir el punto de entrada Android");
}
