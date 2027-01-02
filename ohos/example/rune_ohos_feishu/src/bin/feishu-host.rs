//! Desktop host runner, used for local development of the Rune UI on Windows/macOS/Linux.
//! On OpenHarmony the same crate is built as `--lib` (cdylib) and started by `rune_ohos_main!`.

fn main() {
    rune_app::start();
}
