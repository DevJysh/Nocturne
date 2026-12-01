//! Desktop binary entry point for Nocturne (for local testing & screenshots).

use std::path::PathBuf;
use std::sync::Arc;

use nocturne_app::build_app;
use nocturne_platform::MockPlatform;
use slint::ComponentHandle;

fn main() -> Result<(), slint::PlatformError> {
    let platform = Arc::new(MockPlatform::default());
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/tarot");
    let assets_opt = assets_dir.exists().then_some(assets_dir.as_path());

    let app = build_app(platform, assets_opt)?;
    app.run()
}
