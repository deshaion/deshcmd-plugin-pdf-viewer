use deshcmd_viewer_sdk::{Control, Failure, Output, Request, Session, Viewer, abi, export_viewer};
use hayro::{
    PixmapSettings, RenderCache, RenderSettings,
    hayro_interpret::InterpreterSettings,
    hayro_syntax::{LoadPdfError, Pdf},
    vello_cpu::color::palette::css::WHITE,
};
use std::{fs::File, io::Read};

const MAX_SOURCE: usize = 64 * 1024 * 1024;
const PREFETCH_SOURCE: usize = 1024 * 1024;
const MAX_DIMENSION: u32 = 2048;
type Result<T> = std::result::Result<T, Failure>;

struct PdfViewer;
export_viewer!(PdfViewer);

impl Viewer for PdfViewer {
    const ID: &'static str = "dev.deshhub.deshcmd.pdf";
    const VIEWS: u64 = abi::PAGED_SURFACE | abi::INTERACTION;
    const CONCURRENT: bool = true;
    const PREFETCH: bool = true;
    const INTERACTIVE: bool = true;

    fn prepare(request: &Request<'_>, output: &mut Output<'_>) -> Result<()> {
        render(&load(request, MAX_SOURCE)?, 1, FIT, request, output)
    }

    fn prefetch(request: &Request<'_>, output: &mut Output<'_>) -> Result<()> {
        let pdf = load(request, PREFETCH_SOURCE).map_err(|failure| match failure {
            Failure::Limit => Failure::Skip,
            other => other,
        })?;
        render(&pdf, 1, FIT, request, output)
    }

    fn open(request: &Request<'_>) -> Result<Box<dyn Session>> {
        Ok(Box::new(PdfSession {
            pdf: load(request, MAX_SOURCE)?,
            page: 1,
            zoom: FIT,
        }))
    }
}

const PREVIOUS: u64 = 10;
const NEXT: u64 = 11;
const ZOOM_OUT: u64 = 12;
const RESET: u64 = 13;
const ZOOM_IN: u64 = 14;
const ZOOMS: [u32; 5] = [500, 750, 1000, 1500, 2000];
const FIT: usize = 2;

struct PdfSession {
    pdf: Pdf,
    page: u32,
    zoom: usize,
}

impl Session for PdfSession {
    fn step(
        &mut self,
        request: &Request<'_>,
        event: &abi::Event,
        output: &mut Output<'_>,
    ) -> Result<()> {
        let (mut page, mut zoom) = (self.page, self.zoom);
        match (event.kind, event.action) {
            (abi::ACTION, abi::SHOW_PAGE) => {
                page = u32::try_from(event.value).map_err(|_| Failure::Unsupported)?
            }
            (abi::ACTION, PREVIOUS) => page = page.saturating_sub(1).max(1),
            (abi::ACTION, NEXT) => page = page.saturating_add(1).min(self.pdf.pages().len() as u32),
            (abi::ACTION, ZOOM_OUT) => zoom = zoom.saturating_sub(1),
            (abi::ACTION, RESET) => zoom = FIT,
            (abi::ACTION, ZOOM_IN) => zoom = (zoom + 1).min(ZOOMS.len() - 1),
            (abi::RESIZE, _) => {}
            _ => return Err(Failure::Unsupported),
        }
        render(&self.pdf, page, zoom, request, output)?;
        self.page = page;
        self.zoom = zoom;
        Ok(())
    }
}

fn check_cancelled(request: &Request<'_>) -> Result<()> {
    if request.cancelled() {
        Err(Failure::Cancelled)
    } else {
        Ok(())
    }
}

fn load(request: &Request<'_>, limit: usize) -> Result<Pdf> {
    check_cancelled(request)?;
    let path = request.path()?;
    if !path.metadata().map_err(|_| Failure::Error)?.is_file() {
        return Err(Failure::Unsupported);
    }
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // A file replaced by a FIFO between metadata and open cannot stall this worker.
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options.open(path).map_err(|_| Failure::Error)?;
    let metadata = file.metadata().map_err(|_| Failure::Error)?;
    if !metadata.is_file() {
        return Err(Failure::Unsupported);
    }
    if metadata.len() > limit as u64 {
        return Err(Failure::Limit);
    }
    let mut source = Vec::with_capacity(metadata.len() as usize);
    let mut reader = file.take(limit as u64 + 1);
    let mut buffer = [0; 64 * 1024];
    loop {
        check_cancelled(request)?;
        let count = match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => count,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(Failure::Error),
        };
        if source.len() + count > limit {
            return Err(Failure::Limit);
        }
        source.extend_from_slice(&buffer[..count]);
    }
    let pdf = Pdf::new(source).map_err(|error| match error {
        LoadPdfError::Invalid => Failure::Error,
        LoadPdfError::Decryption(_) => Failure::Unsupported,
    })?;
    check_cancelled(request)?;
    Ok(pdf)
}

fn render(
    pdf: &Pdf,
    page: u32,
    zoom: usize,
    request: &Request<'_>,
    output: &mut Output<'_>,
) -> Result<()> {
    check_cancelled(request)?;
    let pages = pdf.pages();
    let index = page.checked_sub(1).ok_or(Failure::Unsupported)?;
    let source = pages.get(index as usize).ok_or(Failure::Unsupported)?;
    let count = u32::try_from(pages.len()).map_err(|_| Failure::Limit)?;
    let mut budget = request.surface_max_bytes();
    if request.views() & abi::INTERACTION != 0 {
        output.interaction(abi::ON_RESIZE, 0, ZOOMS[zoom])?;
        let status = format!("Page {page} of {count}");
        let percent = format!("{}%", ZOOMS[zoom] / 10);
        budget = budget.saturating_sub(abi::CONTROL_BYTES);
        for (action, label, enabled, shortcut) in [
            (PREVIOUS, "Previous page", page > 1, abi::KEY_PAGE_UP),
            (0, status.as_str(), true, 0),
            (NEXT, "Next page", page < count, abi::KEY_PAGE_DOWN),
            (ZOOM_OUT, "Zoom out", zoom > 0, abi::KEY_MINUS),
            (RESET, percent.as_str(), true, 0),
            (ZOOM_IN, "Zoom in", zoom + 1 < ZOOMS.len(), abi::KEY_PLUS),
        ] {
            let kind = if action == 0 { abi::LABEL } else { abi::BUTTON };
            output.control(Control {
                enabled,
                shortcut,
                ..Control::new(kind, action, label)
            })?;
            budget = budget.saturating_sub(abi::CONTROL_BYTES + label.len() as u64);
        }
    }
    let (width, height) = source.render_dimensions();
    let (max_width, max_height) = request.dimensions();
    let pixels = budget.saturating_sub(abi::PAGE_METADATA_BYTES) / 4;
    let scale = fit_scale(width, height, max_width, max_height, pixels)?;
    // Keep interpreter caches local to each raster. The session retains the parsed PDF.
    let pixmap = hayro::render(
        source,
        &RenderCache::new(),
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            bg_color: WHITE,
        },
    );
    check_cancelled(request)?;
    output.page_rgba(
        pixmap.width().into(),
        pixmap.height().into(),
        pixmap.data_as_u8_slice(),
        page,
        count,
    )
}

fn fit_scale(width: f32, height: f32, max_width: u32, max_height: u32, pixels: u64) -> Result<f32> {
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return Err(Failure::Unsupported);
    }
    let scale = (f64::from(max_width.min(MAX_DIMENSION)) / f64::from(width))
        .min(f64::from(max_height.min(MAX_DIMENSION)) / f64::from(height))
        .min((pixels as f64 / (f64::from(width) * f64::from(height))).sqrt())
        as f32;
    // Match Hayro's dimension rounding and check again before it allocates.
    let fitted_width = (width * scale) as u32;
    let fitted_height = (height * scale) as u32;
    if fitted_width == 0
        || fitted_height == 0
        || fitted_width > max_width.min(MAX_DIMENSION)
        || fitted_height > max_height.min(MAX_DIMENSION)
        || u64::from(fitted_width) * u64::from(fitted_height) > pixels
    {
        return Err(Failure::Limit);
    }
    Ok(scale)
}
