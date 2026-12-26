// The pages of a PDF, by the kit the system has for them. With a path it says how many there are.
// With a page and a side too, it writes the page as a PNG whose larger side is that long.
ObjC.import('AppKit');
ObjC.import('PDFKit');

function run(given) {
  const [path, number, side] = given;
  const pdf = $.PDFDocument.alloc.initWithURL($.NSURL.fileURLWithPath(path));
  if (pdf.isNil() || pdf.isLocked) throw new Error('it cannot be opened');
  if (number === undefined) return `Pages: ${pdf.pageCount}`;
  const page = pdf.pageAtIndex(Number(number) - 1);
  const box = page.boundsForBox($.kPDFDisplayBoxCropBox).size;
  const lies = page.rotation % 180 !== 0;
  const [width, height] = lies ? [box.height, box.width] : [box.width, box.height];
  const scale = Number(side) / Math.max(width, height);
  const across = Math.max(1, Math.round(width * scale));
  const down = Math.max(1, Math.round(height * scale));
  const bits = $.NSBitmapImageRep.alloc.initWithBitmapDataPlanesPixelsWidePixelsHighBitsPerSampleSamplesPerPixelHasAlphaIsPlanarColorSpaceNameBytesPerRowBitsPerPixel(
    null, across, down, 8, 4, true, false, $.NSDeviceRGBColorSpace, 0, 0);
  const sheet = $.NSGraphicsContext.graphicsContextWithBitmapImageRep(bits);
  $.NSGraphicsContext.setCurrentContext(sheet);
  $.NSColor.whiteColor.set;
  $.NSRectFill($.NSMakeRect(0, 0, across, down));
  $.CGContextScaleCTM(sheet.CGContext, scale, scale);
  page.drawWithBoxToContext($.kPDFDisplayBoxCropBox, sheet.CGContext);
  sheet.flushGraphics;
  const png = bits.representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $({}));
  $.NSFileHandle.fileHandleWithStandardOutput.writeData(png);
}
