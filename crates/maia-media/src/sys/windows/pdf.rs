//! The pages of a PDF, drawn by the system.

use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use maia_base::files;
use maia_base::tool::Tools;
use maia_base::work::Cancel;
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream};
use windows::core::Result;

use crate::picture::{self, Picture};

pub(crate) const CAN: bool = true;

/// How long a page may take, or opening the file.
const PATIENCE: Duration = Duration::from_secs(20);
/// How often one that waits looks whether it is still wanted.
const LOOK: Duration = Duration::from_millis(20);
/// The largest file. It is read into memory: as long as the system has it open, nobody could
/// rename or delete it.
const LARGEST: u64 = 256 << 20;

/// An open PDF.
#[derive(Debug)]
pub(crate) struct Pdf {
    document: PdfDocument,
    pages: u32,
}

impl Pdf {
    pub(crate) fn open(path: &Path, _: &Tools, cancel: &Cancel) -> Option<Self> {
        let bytes = files::read_start(path, LARGEST + 1)?;
        if bytes.is_empty() || bytes.len() as u64 > LARGEST {
            return None;
        }
        open(&bytes, cancel).ok().flatten()
    }

    pub(crate) fn pages(&self) -> u32 {
        self.pages
    }

    pub(crate) fn draw(&self, page: u32, side: u32, _: &Tools, cancel: &Cancel) -> Option<Picture> {
        picture::decode(&self.png(page, side, cancel).ok()??, side)
    }

    fn png(&self, page: u32, side: u32, cancel: &Cancel) -> Result<Option<Vec<u8>>> {
        let page = self.document.GetPage(page.saturating_sub(1))?;
        let size = page.Size()?;
        let scale = side as f32 / size.Width.max(size.Height).max(1.0);
        let pixels = |length: f32| (length * scale).round().max(1.0) as u32;
        let options = PdfPageRenderOptions::new()?;
        options.SetDestinationWidth(pixels(size.Width))?;
        options.SetDestinationHeight(pixels(size.Height))?;
        // A page is paper, whatever colours the person has the system in.
        options.SetIsIgnoringHighContrast(true)?;
        let out = InMemoryRandomAccessStream::new()?;
        let drawing = page.RenderWithOptionsToStreamAsync(&out, &options)?;
        let (tell, told) = channel();
        drawing.when(move |done| drop(tell.send(done)))?;
        if wait(&told, cancel).transpose()?.is_none() {
            drawing.Cancel()?;
            return Ok(None);
        }
        let length = u32::try_from(out.Size()?).unwrap_or(0);
        let reader = DataReader::CreateDataReader(&out.GetInputStreamAt(0)?)?;
        reader.LoadAsync(length)?.join()?;
        let mut png = vec![0; length as usize];
        reader.ReadBytes(&mut png)?;
        Ok(Some(png))
    }
}

/// `None` when it takes too long or nobody wants it any more.
fn open(bytes: &[u8], cancel: &Cancel) -> Result<Option<Pdf>> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(bytes)?;
    writer.StoreAsync()?.join()?;
    // Else the stream would close with it.
    writer.DetachStream()?;
    let opening = PdfDocument::LoadFromStreamAsync(&stream)?;
    let (tell, told) = channel();
    opening.when(move |done| drop(tell.send(done)))?;
    let Some(document) = wait(&told, cancel).transpose()? else {
        opening.Cancel()?;
        return Ok(None);
    };
    let pages = document.PageCount()?;
    Ok(Some(Pdf { document, pages }))
}

fn wait<T>(told: &Receiver<T>, cancel: &Cancel) -> Option<T> {
    let begun = Instant::now();
    while !cancel.is_cancelled() && begun.elapsed() < PATIENCE {
        match told.recv_timeout(LOOK) {
            Ok(answer) => return Some(answer),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return None,
        }
    }
    None
}
