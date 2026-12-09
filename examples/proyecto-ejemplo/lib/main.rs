#[path = "src/app.rs"]
mod app;

use app::App;
use kairux::run_app;

fn main() -> std::io::Result<()> {
    run_app(App::new())
}
