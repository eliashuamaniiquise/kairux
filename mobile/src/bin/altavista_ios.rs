#[cfg(target_os = "ios")]
fn main() {
    kairux_mobile::ios::run();
}

#[cfg(not(target_os = "ios"))]
fn main() {
    eprintln!("Altavista iOS se ejecuta en UIKit");
}
