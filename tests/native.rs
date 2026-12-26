use deshcmd_viewer_host::{
    Catalog,
    native::{
        NativeViewer, PageInfo, PreviewError, PreviewRequest, SHOW_PAGE, Snapshot, ViewerEvent,
    },
};
use std::{env, fs, process::Command};

#[test]
fn discovers_and_renders_native_pdf_pages() {
    let temp = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "build",
            "--release",
            "--lib",
            "--locked",
            "--offline",
            "--target",
            deshcmd_viewer_host::TARGET,
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let package_dir = temp.path().join("dev.deshhub.deshcmd.pdf");
    fs::create_dir(&package_dir).unwrap();
    let library = format!(
        "{}deshcmd_pdf{}",
        env::consts::DLL_PREFIX,
        env::consts::DLL_SUFFIX
    );
    let target =
        env::var_os("CARGO_TARGET_DIR").map_or_else(|| "target".into(), std::path::PathBuf::from);
    fs::copy(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(target)
            .join(deshcmd_viewer_host::TARGET)
            .join("release")
            .join(&library),
        package_dir.join(&library),
    )
    .unwrap();
    fs::write(
        package_dir.join("plugin.json"),
        include_bytes!("../plugin.json"),
    )
    .unwrap();
    let catalog = Catalog::scan(&[temp.path().into()]);
    let registry = catalog.registry(|_| true);
    let path = temp.path().join("Café.PDF");
    let package = registry.resolve(&path, None).expect("discover PDF package");
    // SAFETY: The test loads the library just built from this checkout.
    let viewer = unsafe { NativeViewer::load(package, &package.fingerprint) }.unwrap();
    assert!(viewer.supports_prefetch());
    assert!(viewer.supports_sessions());

    fs::write(&path, include_bytes!("../sample.pdf")).unwrap();
    let mut request = PreviewRequest {
        path: &path,
        revision: 1,
        width: 240,
        height: 180,
        scale_milli: 1000,
        max_bytes: 2 * 1024 * 1024,
        cancelled: &|| false,
    };
    let first = viewer.prepare(&request).unwrap();
    assert_page(&first, (120, 180), 1, [255, 0, 0, 255]);
    assert_eq!(viewer.prefetch(&request).unwrap(), first);

    let mut session = viewer.open(&request).unwrap();
    let page = |value| ViewerEvent::Action {
        id: SHOW_PAGE,
        value,
    };
    let second = session.step(&request, page(2)).unwrap();
    assert_page(&second, (120, 180), 2, [0, 0, 255, 255]);
    request.width *= 2;
    request.height *= 2;
    let zoomed = session.step(&request, page(2)).unwrap();
    assert_page(&zoomed, (240, 360), 2, [0, 0, 255, 255]);
    assert_eq!(
        session.step(&request, page(3)),
        Err(PreviewError::Unsupported)
    );

    request.cancelled = &|| true;
    assert_eq!(
        session.step(&request, page(1)),
        Err(PreviewError::Cancelled)
    );
    drop(session);
    request.cancelled = &|| false;
    request.max_bytes = 32 * 1024;
    let budgeted = viewer.prepare(&request).unwrap();
    let Snapshot::Surface { rgba, .. } = page_content(&budgeted) else {
        panic!("expected a budgeted page");
    };
    assert!(rgba.len() + 8 <= request.max_bytes as usize);
    request.max_bytes = 8;
    assert_eq!(viewer.prepare(&request), Err(PreviewError::Limit));
    request.max_bytes = 2 * 1024 * 1024;
    fs::File::create(&path)
        .unwrap()
        .set_len(2 * 1024 * 1024)
        .unwrap();
    assert_eq!(viewer.prefetch(&request), Err(PreviewError::Skip));
    fs::write(&path, "invalid PDF").unwrap();
    assert_eq!(viewer.prepare(&request), Err(PreviewError::Plugin));
}

fn page_content(snapshot: &Snapshot) -> &Snapshot {
    let Snapshot::Interactive {
        interaction,
        content,
    } = snapshot
    else {
        panic!("expected interactive page");
    };
    assert_eq!(interaction.controls.len(), 6);
    content
}

fn assert_page(snapshot: &Snapshot, size: (u32, u32), number: u32, color: [u8; 4]) {
    let Snapshot::Surface {
        width,
        height,
        stride,
        rgba,
        page,
    } = page_content(snapshot)
    else {
        panic!("expected a PDF surface");
    };
    assert_eq!((*width, *height), size);
    assert_eq!(*stride, width * 4);
    assert_eq!(*page, Some(PageInfo { number, count: 2 }));
    let middle = ((height / 2) * stride + (width / 2) * 4) as usize;
    assert_eq!(rgba[middle..middle + 4], color);
}
