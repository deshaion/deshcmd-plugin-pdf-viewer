# DeshCmd PDF viewer

The standalone viewer displays local PDF files in F3 Quick View. The first page can be prefetched once the viewer has loaded. The page controls open a session on demand, and zoom renders a new page at the requested resolution. Click the zoom percentage to fit the page again. Click the page to focus it, then use **Page Up**, **Page Down**, **+**, and **−**. **Shift+Page Up** and **Shift+Page Down** extend the file selection. Use **Enter** or **Space** to activate a focused page or zoom button. **F3** still toggles Quick View.

## Install

1. Download the ZIP for your DeshCmd installation from the GitHub release’s **Assets**. Packages are available for Linux, Windows, and macOS on x86-64 and ARM64.
2. Open **Settings → Quick View → Plugins → Plugin folders**. Extract the ZIP into one of the listed roots so that `dev.deshhub.deshcmd.pdf` contains `plugin.json` and the native library.
3. Click **Rescan**, enable the package, and save. Select [sample.pdf](sample.pdf) and press **F3**. The first page is red and the second is blue.

To build from source, run `cargo build --release --locked` from this repository with Rust 1.95 or newer. Cargo fetches the viewer SDK from the pinned DeshCmd revision in `Cargo.toml`. Create a `dev.deshhub.deshcmd.pdf` directory in a plugin root and copy [plugin.json](plugin.json) and the library from `target/release/` into it. Use `libdeshcmd_pdf.so` on Linux, `libdeshcmd_pdf.dylib` on macOS, or `deshcmd_pdf.dll` on Windows.

This plugin requires a DeshCmd host with ABI v1.3 and `paged-surface.v1`. On v1.5 hosts it declares its controls and shortcuts through `interaction.v1` and maintains the selected page and zoom in the plugin session. It uses [Hayro](https://docs.rs/hayro/0.10.0/hayro/) for CPU rasterization with embedded fonts and character maps. The renderer links into the plugin. Hayro's crate code is available under Apache-2.0 or MIT. See its upstream notices for the embedded assets.

Foreground previews and sessions accept source files up to 64 MiB. Nearby prefetch skips files above 1 MiB and stays within the host's 2 MiB snapshot budget. Full-page raster output is limited to 2048 pixels per side. Cancellation is checked between reads and around parsing and rasterization. An in-progress Hayro call finishes before it releases the worker. PDFs that require a password fall back to the built-in preview. Support for some PDF features, including certain transparency groups, is limited by the renderer.

## Linux verification

Run the native test from this repository.

```sh
cargo test --locked
```

To run the host UI smoke test from a DeshCmd checkout, place this plugin checkout at `viewer-plugins/pdf` inside it and run `cargo build --release --locked` in the plugin checkout. The host test reads the manifest, sample, and release library from that location.

```sh
cargo test --locked -p deshcmd-ui quick_view_native_pdf_handles_paging_zoom_resize_and_close -- --ignored
```

For the headless focus-to-paint benchmark, set `DESHCMD_PREVIEW_BENCH_DIR` to a directory with at least six PDFs and `DESHCMD_PREVIEW_BENCH_PLUGIN_ROOT` to the directory containing the installed package folder. Run the same command with a directory of JPEGs and the plugin root unset for the built-in viewer.

```sh
cargo test --release --locked -p deshcmd-ui --features perf quick_view_prefetch_latency -- --ignored --nocapture
```

The Linux release benchmark used six copies of the two-page sample and six 3600×2400 JPEGs. Each condition ran five times with the viewer library already loaded and the disk cache off.

| Scenario | PDF p95 off / on | JPEG p95 off / on |
| --- | --- | --- |
| Open after a pause | 8.3 / 4.5 ms | 132.9 / 3.5 ms |
| Sequential focus | 4.2 / 2.6 ms | 116.6 / 3.0 ms |
| Rapid navigation then stop | 4.2 / 2.4 ms | 132.2 / 1.5 ms |
| Jump beyond prediction | 2.0 / 2.5 ms | 106.2 / 117.8 ms |

No target was decoded twice. Peak combined preview cache usage with prefetch was 7.9 MiB for the PDF workload and 6.6 MiB for JPEGs. These measurements use different fixtures and describe the tested workloads.
