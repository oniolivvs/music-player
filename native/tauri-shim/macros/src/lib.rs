use proc_macro::TokenStream;

/// No-op replacement for `#[tauri::command]` when sharing `src-tauri/src/*.rs`
/// modules directly with the pure native `eframe`/`egui` binary (no WebView2).
#[proc_macro_attribute]
pub fn command(_attr: TokenStream, item: TokenStream) -> TokenStream {
    item
}
