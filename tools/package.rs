use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

fn run(command: &mut Command) -> io::Result<()> {
    if command.status()?.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("falló {command:?}")))
    }
}

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

fn cargo(target: &str) -> Command {
    let mut cargo = Command::new("cargo");
    cargo
        .arg("build")
        .args([
            "--locked",
            "--release",
            "--target",
            target,
            "--manifest-path",
        ])
        .arg(root().join("mobile/Cargo.toml"))
        .env("CARGO_TARGET_DIR", root().join("target/mobile"));
    cargo
}

fn java(tool: &str) -> Command {
    match env::var_os("JAVA_HOME") {
        Some(home) => Command::new(PathBuf::from(home).join("bin").join(tool)),
        None => Command::new(tool),
    }
}

fn android(abi: &str) -> io::Result<()> {
    let target = match abi {
        "x86_64" => "x86_64-linux-android",
        "arm64-v8a" => "aarch64-linux-android",
        _ => return Err(io::Error::other("ABI: x86_64 o arm64-v8a")),
    };
    let sdk = env::var_os("ANDROID_SDK_ROOT")
        .or_else(|| env::var_os("ANDROID_HOME"))
        .map(PathBuf::from)
        .or_else(|| env::home_dir().map(|home| home.join("Android/Sdk")))
        .ok_or_else(|| io::Error::other("indica ANDROID_SDK_ROOT"))?;
    let build_tools = sdk
        .join("build-tools")
        .join(env::var("ANDROID_BUILD_TOOLS").unwrap_or_else(|_| "36.0.0".into()));
    let host = match env::consts::OS {
        "linux" => "linux-x86_64",
        "macos" => "darwin-x86_64",
        _ => {
            return Err(io::Error::other(
                "usa un host Linux o macOS para preparar el APK",
            ));
        }
    };
    let linker = sdk
        .join("ndk")
        .join(env::var("ANDROID_NDK_VERSION").unwrap_or_else(|_| "28.2.13676358".into()))
        .join("toolchains/llvm/prebuilt")
        .join(host)
        .join("bin")
        .join(format!("{target}30-clang"));
    let linker_key = format!(
        "CARGO_TARGET_{}_LINKER",
        target.to_uppercase().replace('-', "_")
    );
    run(cargo(target).arg("--lib").env(linker_key, linker))?;

    let out = root().join("target/android").join(abi);
    let stage = out.join("stage");
    fs::create_dir_all(stage.join("lib").join(abi))?;
    fs::create_dir_all(stage.join("assets/licenses"))?;
    fs::copy(
        root()
            .join("target/mobile")
            .join(target)
            .join("release/libkairux_mobile.so"),
        stage.join("lib").join(abi).join("libkairux_mobile.so"),
    )?;
    fs::copy(
        root().join("assets/type/OFL.txt"),
        stage.join("assets/licenses/Noto-OFL.txt"),
    )?;
    fs::copy(
        root().join("assets/type/Roboto-OFL.txt"),
        stage.join("assets/licenses/Roboto-OFL.txt"),
    )?;
    let unsigned = out.join("unsigned.apk");
    run(Command::new(build_tools.join("aapt2"))
        .args(["link", "-I"])
        .arg(sdk.join("platforms/android-36/android.jar"))
        .arg("--manifest")
        .arg(root().join("android/AndroidManifest.xml"))
        .arg("-o")
        .arg(&unsigned))?;
    run(Command::new("zip")
        .current_dir(&stage)
        .args(["-q", "-0"])
        .arg(&unsigned)
        .arg(format!("lib/{abi}/libkairux_mobile.so"))
        .arg("assets/licenses/Noto-OFL.txt")
        .arg("assets/licenses/Roboto-OFL.txt"))?;
    let aligned = out.join("aligned.apk");
    run(Command::new(build_tools.join("zipalign"))
        .args(["-P", "16", "-f", "4"])
        .arg(&unsigned)
        .arg(&aligned))?;
    let key = root().join("target/android/debug.jks");
    if !key.exists() {
        run(java("keytool")
            .args(["-genkeypair", "-keystore"])
            .arg(&key)
            .args([
                "-storepass",
                "android",
                "-keypass",
                "android",
                "-alias",
                "androiddebugkey",
                "-dname",
                "CN=Altavista Debug",
                "-keyalg",
                "RSA",
                "-keysize",
                "2048",
                "-validity",
                "10000",
            ]))?;
    }
    let apk = out.join("altavista.apk");
    let signing_tool = || {
        let mut command = Command::new(build_tools.join("apksigner"));
        if let Some(jdk) = env::var_os("JAVA_HOME") {
            let paths = std::iter::once(PathBuf::from(jdk).join("bin")).chain(
                env::split_paths(&env::var_os("PATH").unwrap_or_default()).collect::<Vec<_>>(),
            );
            if let Ok(path) = env::join_paths(paths) {
                command.env("PATH", path);
            }
        }
        command
    };
    let mut signer = signing_tool();
    run(signer
        .args(["sign", "--ks"])
        .arg(key)
        .args([
            "--ks-key-alias",
            "androiddebugkey",
            "--ks-pass",
            "pass:android",
            "--key-pass",
            "pass:android",
            "--out",
        ])
        .arg(&apk)
        .arg(&aligned))?;
    run(signing_tool().arg("verify").arg(&apk))?;
    println!("{}", apk.display());
    Ok(())
}

fn ios() -> io::Result<()> {
    if env::consts::OS != "macos" {
        return Err(io::Error::other(
            "el paquete de iOS requiere macOS con Xcode",
        ));
    }
    let target = if env::consts::ARCH == "aarch64" {
        "aarch64-apple-ios-sim"
    } else {
        "x86_64-apple-ios"
    };
    run(cargo(target)
        .args(["--bin", "Altavista"])
        .env("IPHONEOS_DEPLOYMENT_TARGET", "16.0"))?;
    let app = root().join("target/ios/Altavista.app");
    fs::create_dir_all(&app)?;
    fs::copy(
        root()
            .join("target/mobile")
            .join(target)
            .join("release/Altavista"),
        app.join("Altavista"),
    )?;
    fs::copy(root().join("ios/Info.plist"), app.join("Info.plist"))?;
    fs::copy(root().join("assets/type/OFL.txt"), app.join("Noto-OFL.txt"))?;
    fs::copy(
        root().join("assets/type/Roboto-OFL.txt"),
        app.join("Roboto-OFL.txt"),
    )?;
    run(Command::new("codesign")
        .args(["--force", "--sign", "-"])
        .arg(&app))?;
    println!("{}", app.display());
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    let result = match args.as_slice() {
        [platform, abi] if platform == "android" => android(abi),
        [platform] if platform == "ios" => ios(),
        _ => Err(io::Error::other("uso: kairux-package android <ABI> | ios")),
    };
    if let Err(error) = result {
        eprintln!("{error}");
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
