//! Files come from strangers, so no program opens one with all the rights of the person.

use std::fs;

use maia_base::tool::Tools;
use maia_base::work::Cancel;

use crate::testing::Folder;
use crate::thumbnail::{Scratch, Surroundings};
use crate::{media, office, photo_tools};

/// Says whether it was started without a way to more rights.
const CONFINED: &str =
    r#"grep -q "NoNewPrivs:.*1" /proc/self/status && touch "${0%/*/*}/confined-${0##*/}""#;

#[test]
fn every_program_that_opens_a_file_is_confined() {
    let folder = Folder::new();
    let programs = [
        "ffprobe", "pdfinfo", "pdftoppm", "magick", "heif-dec", "dcraw", "soffice",
    ];
    for program in programs {
        // All fail but the one after which another is asked.
        let end = if program == "pdfinfo" {
            "echo Pages: 1"
        } else {
            "exit 1"
        };
        folder.program(program, &format!("{CONFINED}; {end}"));
    }
    let file = |name| folder.file(name, "from a stranger");
    let tools = Tools::stand_ins(&folder.join("bin"));
    let cancel = Cancel::new();
    let with = Surroundings {
        tools: &tools,
        scratch: &Scratch::new(folder.join("scratch")),
        cancel: &cancel,
    };
    assert!(media::probe(&file("a.mp4"), &tools, &cancel).is_none());
    let pdf = file("a.pdf");
    let pdf = media::Pdf::open(&pdf, &tools, &cancel).unwrap();
    assert!(pdf.draw(1, 100, &tools, &cancel).is_none());
    assert!(photo_tools::load(&file("a.heic"), 100, &with).is_none());
    assert!(photo_tools::load(&file("a.nef"), 100, &with).is_none());
    let cache = folder.join("cache");
    assert!(office::to_pdf(&file("a.odt"), &cache, &tools, &cancel).is_err());
    for program in programs {
        let said = folder.join(format!("confined-{program}"));
        assert!(fs::exists(said).unwrap(), "{program}");
    }
}
