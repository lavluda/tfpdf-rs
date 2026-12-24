//! Small files that unpack to far more than their size. The allocator of this program aborts it
//! long before the memory of the machine is full.
//!
//! `BOMB=<name> cargo test --test bombs -- --nocapture` prints the peak of one file.

mod pdf;

use cap::Cap;
use pdf::{Builder, deflate, draw, stream};
use std::process::Command;
use std::time::{Duration, Instant};
use tfpdf::{CreationDate, Document, Error, Import, Limits, PageBox, SourcePdf};

const MEGABYTE: usize = 1024 * 1024;

#[global_allocator]
static MEMORY: Cap<std::alloc::System> = Cap::new(std::alloc::System, 3 * 1024 * MEGABYTE);

/// What each bomb would unpack to.
const HUGE: usize = 512 * MEGABYTE;

fn repeated(byte: u8, count: usize) -> impl Iterator<Item = Vec<u8>> {
    (0..count.div_ceil(MEGABYTE)).map(move |_| vec![byte; MEGABYTE])
}

fn contents(entries: &str, content: &[u8]) -> Vec<u8> {
    Builder::new("/Contents 4 0 R", &[stream(entries, content)]).table()
}

/// A page whose resources are object 6, in the object stream 4. Object 5 is the xref stream.
fn object_stream(entries: &str, content: &[u8], count: usize) -> Vec<u8> {
    let object = stream(&format!("/Type/ObjStm{entries}"), content);
    let rows: Vec<_> = (0..count).map(|_| (2, 4, 0)).collect();
    Builder::new("/Resources 6 0 R", &[object]).cross_reference_stream(&rows)
}

/// Objects that all start at the same place of an object stream.
fn same_place(start: &str, length: usize, count: usize) -> Vec<u8> {
    let index: String = (6..6 + count)
        .map(|number| format!("{number} 0 "))
        .collect();
    let entries = format!("/N {count}/First {}/Filter/FlateDecode", index.len());
    let content = [(index + start).into_bytes(), vec![b' '; length]];
    object_stream(&entries, &deflate(content), count)
}

/// Object streams of 30 KB that give much after the first of two filters.
fn many_object_streams(byte: u8, megabytes: usize) -> Vec<u8> {
    let content = deflate(repeated(byte, megabytes * MEGABYTE));
    let entries = "/Type/ObjStm/N 1/First 4/Filter[/FlateDecode/ASCIIHexDecode]";
    let objects = vec![stream(entries, &content); 300];
    let rows: Vec<_> = (4..304).map(|container| (2, container, 0)).collect();
    Builder::new("", &objects).cross_reference_stream(&rows)
}

/// Resources that name objects with the same value, each in its own object stream.
fn many_values(value: &[u8], count: usize) -> Vec<u8> {
    let names: String = (100..100 + count)
        .map(|number| format!("{number} 0 R "))
        .collect();
    many_objects(&format!("/Resources<</A[{names}]>>"), value, count)
}

/// The objects have the numbers from 100 on.
fn many_objects(page: &str, value: &[u8], count: usize) -> Vec<u8> {
    let objects: Vec<_> = (100..100 + count)
        .map(|number| {
            let content = [format!("{number} 0 ").as_bytes(), value].concat();
            let entries = "/Type/ObjStm/N 1/First 6/Filter[/FlateDecode/FlateDecode]";
            stream(entries, &deflate([deflate([content])]))
        })
        .collect();
    let empty = (0, 0, 0);
    let mut rows = vec![empty; 95 - count];
    rows.extend((4..4 + count).map(|container| (2, container, 0)));
    Builder::new(page, &objects).cross_reference_stream(&rows)
}

/// Deflate blocks with the largest tables and no data.
fn empty_blocks(length: usize) -> Vec<u8> {
    let mut bits: Vec<u8> = Vec::new();
    // Numbers start with their lowest bit, and codes with their highest one.
    let number = |bits: &mut Vec<u8>, value: u32, count: u32| {
        bits.extend((0..count).map(|bit| u8::from(value >> bit & 1 == 1)));
    };
    let code = |bits: &mut Vec<u8>, value: u32, count: u32| {
        bits.extend((0..count).rev().map(|bit| u8::from(value >> bit & 1 == 1)));
    };
    // Dynamic tables for 286 lengths, 30 distances, and 19 lengths of codes.
    for (value, count) in [(0, 1), (2, 2), (29, 5), (29, 5), (15, 4)] {
        number(&mut bits, value, count);
    }
    for symbol in [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ] {
        let length = match symbol {
            8 => 1,
            9 => 2,
            4 | 5 => 3,
            _ => 0,
        };
        number(&mut bits, length, 3);
    }
    for (value, count, times) in [(0, 1, 226), (2, 2, 60), (6, 3, 2), (7, 3, 28)] {
        (0..times).for_each(|_| code(&mut bits, value, count));
    }
    // The end of the block.
    code(&mut bits, 226 * 2 + 30, 9);
    let block: Vec<u8> = bits
        .repeat(8)
        .chunks(8)
        .map(|bits| bits.iter().rev().fold(0, |byte, bit| byte << 1 | bit))
        .collect();
    let blocks = block.repeat(length / block.len());
    [&[0x78, 0x9C], blocks.as_slice(), &[3, 0, 0, 0, 0, 1]].concat()
}

fn lzw(count: usize) -> Vec<u8> {
    let mut packed = Vec::new();
    let mut encoder = weezl::encode::Encoder::with_tiff_size_switch(weezl::BitOrder::Msb, 8);
    let zeros = std::io::BufReader::new(std::io::Read::take(std::io::repeat(0), count as u64));
    encoder
        .into_stream(&mut packed)
        .encode_all(zeros)
        .status
        .unwrap();
    packed
}

fn png(width: u32, height: u32, color: u8, data: &[u8]) -> Vec<u8> {
    let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
    let header = [
        &width.to_be_bytes()[..],
        &height.to_be_bytes(),
        &[8, color, 0, 0, 0],
    ]
    .concat();
    for (name, content) in [
        (b"IHDR", header.as_slice()),
        (b"IDAT", data),
        (b"IEND", b""),
    ] {
        file.extend(u32::try_from(content.len()).unwrap().to_be_bytes());
        file.extend(name);
        file.extend(content);
        file.extend([0; 4]);
    }
    file
}

fn gif(width: u16, height: u16) -> Vec<u8> {
    let [w, h] = [width, height].map(u16::to_le_bytes);
    let screen = [b"GIF89a".as_slice(), &w, &h, &[0x80, 0, 0], &[0; 6]].concat();
    let frame = [
        b",".as_slice(),
        &[0; 4],
        &w,
        &h,
        &[0, 2, 2, 0x4C, 1, 0],
        b";",
    ]
    .concat();
    [screen, frame].concat()
}

/// Each name with a function that makes the file, because all together need much memory.
type Bomb = (&'static str, fn() -> Vec<u8>);

/// Files whose objects may need the whole limit.
const MOST_MEMORY: &[&str] = &[
    "content-same-stream",
    "object-stream-values",
    "object-stream-same-value",
    "cross-reference-entries",
    "small-dictionaries",
    "content-long-hex",
    "escaped-names",
    "resources",
    "link-border",
    "many-small-objects",
];

const REFUSED: &[Bomb] = &[
    ("content-flate", || {
        contents("/Filter/FlateDecode", &deflate(repeated(b' ', HUGE)))
    }),
    ("content-lzw", || contents("/Filter/LZWDecode", &lzw(HUGE))),
    ("content-ascii85", || {
        let digits = deflate(repeated(b'z', HUGE / 4).chain([b"~>".to_vec()]));
        contents("/Filter[/FlateDecode/ASCII85Decode]", &digits)
    }),
    ("content-hex", || {
        let digits = deflate(repeated(b'2', HUGE));
        contents("/Filter[/FlateDecode/ASCIIHexDecode]", &digits)
    }),
    ("content-predictor", || {
        let entries = "/Filter/FlateDecode/DecodeParms<</Predictor 12/Columns 1023>>";
        contents(entries, &deflate(repeated(0, HUGE)))
    }),
    ("content-chain", || {
        let twice = deflate([deflate(repeated(b' ', HUGE))]);
        contents("/Filter[/FlateDecode/FlateDecode]", &twice)
    }),
    ("content-many-filters", || {
        let filters = "/ASCIIHexDecode".repeat(200_000);
        contents(&format!("/Filter[{filters}]"), &[b'0'; 100_000])
    }),
    ("content-same-stream", || {
        let page = format!("/Contents[{}]", "4 0 R ".repeat(200));
        let content = deflate(repeated(b' ', 8 * MEGABYTE));
        Builder::new(&page, &[stream("/Filter/FlateDecode", &content)]).table()
    }),
    ("object-stream", || {
        let content = deflate(
            [b"6 0 <<>>".to_vec()]
                .into_iter()
                .chain(repeated(b' ', HUGE)),
        );
        object_stream("/N 1/First 4/Filter/FlateDecode", &content, 1)
    }),
    ("object-stream-values", || {
        let zeros = (0..16).map(|_| b"0 ".repeat(MEGABYTE / 2));
        let start = [b"6 0 [".to_vec()].into_iter();
        let content = deflate(start.chain(zeros).chain([b"]".to_vec()]));
        object_stream("/N 1/First 4/Filter/FlateDecode", &content, 1)
    }),
    ("object-stream-same-value", || {
        let index: String = (6..3006).map(|number| format!("{number} 0 ")).collect();
        let value = format!("[{}]", "0 ".repeat(20_000));
        let entries = format!("/N 3000/First {}/Filter/FlateDecode", index.len());
        object_stream(&entries, &deflate([(index + &value).into_bytes()]), 3000)
    }),
    ("cross-reference-stream", || {
        let mut builder = Builder::new("", &[]);
        let start = builder.file.len();
        let rows = deflate(repeated(0, HUGE));
        let entries = "/Type/XRef/Size 9/W[1 4 2]/Root 1 0 R/Filter/FlateDecode";
        builder.add(&stream(entries, &rows));
        builder.end(start)
    }),
    ("cross-reference-entries", || {
        let mut builder = Builder::new("", &[]);
        let start = builder.file.len();
        let rows = deflate(repeated(1, 24 * MEGABYTE));
        let entries = "/Type/XRef/Size 25000000/W[1 0 0]/Root 1 0 R/Filter/FlateDecode";
        builder.add(&stream(entries, &rows));
        builder.end(start)
    }),
    ("streams-in-streams", || {
        // Each stream reaches to the end of the file, over all later ones.
        let count = 3000;
        let mut builder = Builder::new("", &[]);
        let head = |length: usize| format!("<</Length {length:08}>>stream\n");
        let row = "0000 0 obj\n".len() + head(0).len();
        for number in 0..count {
            builder.offsets.push(builder.file.len());
            let rest = (count - number - 1) * row + MEGABYTE;
            let object = format!("{:04} 0 obj\n{}", number + 4, head(rest));
            builder.file.extend(object.bytes());
        }
        builder.file.extend(vec![b' '; MEGABYTE]);
        builder.file.extend(b"endstream endobj\n");
        builder.table()
    }),
    ("strings-without-end", || {
        // Objects at each second byte, and each reads up to the end of the file.
        let mut builder = Builder::new("", &[]);
        for number in 4..20_000 {
            builder.offsets.push(builder.file.len());
            builder.file.extend(format!("{number} 0 obj(").bytes());
        }
        builder.file.extend(vec![b' '; MEGABYTE]);
        builder.table()
    }),
    ("object-stream-strings-without-end", || {
        same_place("(", MEGABYTE, 4000)
    }),
    ("object-stream-hex-without-end", || {
        same_place("<", 16 * MEGABYTE, 2000)
    }),
    ("streams-without-end", || {
        let mut builder = Builder::new("", &vec![b"<<>>stream\n".to_vec(); 20_000]);
        builder.file.extend(vec![b'e'; MEGABYTE]);
        builder.table()
    }),
    ("damaged-object-streams", || {
        // The first filter gives 30 MB, and the second one fails or gives nothing.
        many_object_streams(b'z', 30)
    }),
    ("shrinking-object-streams", || many_object_streams(b' ', 30)),
    ("content-filter-names", || {
        let page = format!("/Contents[{}]", "4 0 R ".repeat(5000));
        let filters = "/FlateDecode".repeat(20_000);
        let object = stream(&format!("/Filter[{filters}]"), b"");
        Builder::new(&page, &[object]).table()
    }),
    ("content-tiny-parts", || {
        let parts = b"5 0 R ".repeat(1_000_000);
        let content = deflate([b"7 0 [".to_vec(), parts, b"]".to_vec()]);
        let container = stream("/Type/ObjStm/N 1/First 4/Filter/FlateDecode", &content);
        let part = stream("/Filter/FlateDecode", &deflate([]));
        Builder::new("/Contents 7 0 R", &[container, part]).cross_reference_stream(&[(2, 4, 0)])
    }),
    ("small-dictionaries", || {
        let values = b"<</A 1>>".repeat(1_500_000);
        let content = [b"6 0 [".as_slice(), &values, b"]"].concat();
        object_stream("/N 1/First 4/Filter/FlateDecode", &deflate([content]), 1)
    }),
    ("packed-parameters", || {
        let entries = format!(
            "/Filter/FlateDecode/DecodeParms<</X[{}]>>",
            "0 ".repeat(400_000)
        );
        let object = stream(&entries, &deflate([b"0 0 m".to_vec()]));
        Builder::with_pages(150, "/Contents 4 0 R", &[object]).table()
    }),
    ("content-long-hex", || {
        contents("/Filter/ASCIIHexDecode", &b"20".repeat(40 * MEGABYTE))
    }),
    ("escaped-names", || {
        // In the output each byte has three.
        let content = [vec![b'/'], vec![1; 30 * MEGABYTE]].concat();
        many_values(&content, 15)
    }),
    ("huffman-tables", || {
        let content = deflate([empty_blocks(30 * MEGABYTE)]);
        let page = format!("/Contents[{}]", "4 0 R ".repeat(70));
        let object = stream("/Filter[/FlateDecode/FlateDecode]", &content);
        Builder::new(&page, &[object]).table()
    }),
    ("link-names", || {
        let key = "K".repeat(10 * MEGABYTE);
        let content = deflate([format!("6 0 <</{key} 1>>").into_bytes()]);
        let link = "<</Subtype/Link/Rect[1 1 9 9]/BS 6 0 R/A<</S/URI/URI(https://example.org)>>>>";
        let page = format!("/Annots[{}]", link.repeat(40));
        let object = stream("/Type/ObjStm/N 1/First 4/Filter/FlateDecode", &content);
        Builder::new(&page, &[object]).cross_reference_stream(&[(2, 4, 0)])
    }),
    ("resources", || {
        let content = [
            b"6 0 <</A[".to_vec(),
            b"1 ".repeat(3_000_000),
            b"]>>".to_vec(),
        ];
        object_stream("/N 1/First 4/Filter/FlateDecode", &deflate(content), 1)
    }),
    ("link-border", || {
        // Eight levels, each with ten references to the next one.
        let level = |number: usize| format!("[{}]", format!("{number} 0 R ").repeat(10));
        let mut objects: Vec<Vec<u8>> = (5..12).map(|next| level(next).into_bytes()).collect();
        objects.push(b"[0 0 0 0 0 0 0 0 0 0]".to_vec());
        let link =
            "<</Subtype/Link/Rect[1 1 9 9]/Border 4 0 R/A<</S/URI/URI(https://example.org)>>>>";
        Builder::new(&format!("/Annots[{}]", link.repeat(4)), &objects).table()
    }),
    ("png-long-row", || {
        let width = 64 * MEGABYTE - 1;
        png(width as u32, 1, 6, &deflate(repeated(0, 4 * width + 1)))
    }),
    // A header alone must not reserve what it claims.
    ("gif-header", || gif(u16::MAX, u16::MAX)),
    ("png-header", || {
        png(u32::MAX, u32::MAX, 6, &deflate([vec![0; 100]]))
    }),
    ("png-rows", || {
        let data = deflate(repeated(0, HUGE));
        png(MEGABYTE as u32 / 4 - 1, 2048, 0, &data)
    }),
];

const HARMLESS: &[Bomb] = &[
    ("same-place", || {
        // Thousands of entries for one stream.
        let content = vec![b' '; MEGABYTE];
        let builder = Builder::new("/Contents 4 0 R", &[stream("", &content)]);
        let place = builder.offsets[3];
        builder.cross_reference_stream(&vec![(1, place, 0); 5000])
    }),
    ("lengths-in-one-object-stream", || {
        // The length of each stream is in the same large object stream.
        let content = [b"6 0 1 ".to_vec(), vec![b' '; 24 * MEGABYTE]].concat();
        let container = stream(
            "/Type/ObjStm/N 1/First 4/Filter/FlateDecode",
            &deflate([content]),
        );
        let user = b"<</Length 6 0 R>>stream\nx\nendstream".to_vec();
        let mut objects = vec![container, b"null".to_vec()];
        objects.extend(vec![user; 2000]);
        let mut builder = Builder::new("", &objects);
        let table = builder.offsets.clone();
        let start = builder.file.len();
        let mut rows = Vec::new();
        for (number, offset) in [0].iter().chain(&table).chain([&start]).enumerate() {
            let (kind, place) = if number == 6 { (2, 4) } else { (1, *offset) };
            rows.push(kind);
            rows.extend(u32::try_from(place).unwrap().to_be_bytes());
            rows.extend([0; 2]);
        }
        let entries = format!("/Type/XRef/Size {}/W[1 4 2]/Root 1 0 R", rows.len() / 7);
        builder.add(&stream(&entries, &rows));
        builder.end(start)
    }),
    ("packed-entries", || {
        // The output needs none of these values.
        let entries = format!("/X[{}]/Filter/FlateDecode", "0 ".repeat(400_000));
        let object = stream(&entries, &deflate([b"0 0 m".to_vec()]));
        Builder::with_pages(200, "/Contents 4 0 R", &[object]).table()
    }),
    ("escaped-text", || {
        // Each character needs a backslash.
        let text = format!("({})", r"\\".repeat(5 * MEGABYTE));
        many_values(text.as_bytes(), 1)
    }),
    ("escaped-address", || {
        let text = format!("({})", r"\\".repeat(5 * MEGABYTE));
        let link = "/Annots[<</Subtype/Link/Rect[1 1 9 9]/A<</S/URI/URI 100 0 R>>>>]";
        many_objects(link, text.as_bytes(), 1)
    }),
    ("many-small-objects", || {
        let mut builder = Builder::new("/Contents 4 0 R", &[stream("", b"0 0 m 9 9 l S")]);
        for number in 0..250_000 {
            let element = format!("<</Type/StructElem/S/P/P 2 0 R/Pg 3 0 R/K[{number}]>>");
            builder.add(element.as_bytes());
        }
        builder.table()
    }),
    ("length-in-itself", || {
        // The length of the object stream is an object inside it.
        let container = b"<</Type/ObjStm/N 1/First 4/Length 6 0 R>>stream\n6 0 5\nendstream";
        Builder::new("", &[container.to_vec()]).cross_reference_stream(&[(2, 4, 0)])
    }),
    ("page-tree", || {
        // Twenty levels, each with ten references to the next one.
        let kids = |number: usize| format!("{number} 0 R ").repeat(10);
        let node = |next: usize| format!("<</Type/Pages/Count 1/Kids[3 0 R {}]>>", kids(next));
        let objects: Vec<Vec<u8>> = (5..25).map(|next| node(next).into_bytes()).collect();
        let mut file = Builder::new("", &objects).table();
        let at = file.windows(8).position(|w| w == b"Kids[3 0").unwrap();
        file[at + 5] = b'4';
        file
    }),
];

/// Runs each file in its own process, because the allocator only knows the highest peak.
#[test]
fn bombs_stay_small() {
    if let Ok(name) = std::env::var("BOMB") {
        return measure(&name);
    }
    for (name, _) in REFUSED.iter().chain(HARMLESS) {
        let mut program = Command::new(std::env::current_exe().unwrap());
        program.args(["--exact", "bombs_stay_small", "--nocapture"]);
        let output = program.env("BOMB", name).output().unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        print!("{text}");
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{name}: {error}");
        assert!(text.contains(&format!("{name}: ")), "{name} did not run");
    }
}

/// Draws one file, and checks the result, the time and the memory.
fn measure(name: &str) {
    let refused = REFUSED.iter().find(|(known, _)| *known == name);
    let harmless = HARMLESS.iter().find(|(known, _)| *known == name);
    let (_, make) = refused.or(harmless).unwrap();
    let file = make();
    let start = Instant::now();
    let result = draw(&file);
    let time = start.elapsed();
    let peak = MEMORY.max_allocated() / MEGABYTE;
    println!(
        "{name}: {} KB, {peak} MB, {time:.1?}, {:?}",
        file.len() / 1024,
        result.as_ref().map(Vec::len)
    );
    assert_eq!(result.is_err(), refused.is_some(), "{name}");
    // Much more than a release build needs: this one is not optimised, and CI machines are slow.
    assert!(time < Duration::from_secs(40), "{name}: {time:?}");
    // The limit for one file, and what the test and the unpacking of a stream need.
    let most = if MOST_MEMORY.contains(&name) {
        600
    } else {
        160
    };
    assert!(peak < most, "{name}: {peak} MB");
}

/// 60 MB of images, 50,000 objects, and pages with large contents in one and in two streams.
#[test]
fn large_file_still_works() {
    let mut noise = 1_u32;
    let mut image = vec![0; 6 * MEGABYTE];
    for byte in &mut image {
        noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *byte = noise.to_be_bytes()[0];
    }
    let drawing = deflate([b"0 0 m 10 10 l S\n".repeat(MEGABYTE)]);
    let mut objects = vec![
        stream("/Filter/FlateDecode", &drawing),
        stream("/Filter/LZWDecode", &lzw(20 * MEGABYTE)),
    ];
    objects.extend(vec![stream("/Type/XObject/Subtype/Image", &image); 10]);
    objects.extend(vec![b"<</Type/Annot/Rect[1 2 3 4]/F 4>>".to_vec(); 50_000]);
    for page in ["/Contents 4 0 R", "/Contents[4 0 R 5 0 R]"] {
        let page = format!("{page}/Resources<</XObject<</X 6 0 R/Y 15 0 R>>>>");
        let file = Builder::new(&page, &objects).table();
        let start = Instant::now();
        let result = draw(&file).unwrap();
        println!(
            "large: {} MB, {:.1?}",
            file.len() / MEGABYTE,
            start.elapsed()
        );
        assert!(result.len() > 2 * image.len());
    }
}

#[test]
fn a_caller_can_change_the_limits() {
    let file = contents("", &[b' '; 1000]);
    let read = |stream, total| {
        let source = SourcePdf::with_limits(
            &file,
            Limits::default().with_stream(stream).with_total(total),
        )?;
        Document::new(CreationDate::new(2024, 1, 1, 0, 0, 0)?).import_page(&source, 1)
    };
    read(1000, 100_000).unwrap();
    assert!(matches!(read(999, 100_000), Err(Error::LimitExceeded)));
    assert!(matches!(read(1000, 100), Err(Error::LimitExceeded)));
}

/// All pages that a document takes from a file share the work, or many pages with one large content
/// would take endless time.
#[test]
fn the_pages_of_a_document_share_the_limits() {
    let content = deflate(repeated(b' ', 16 * MEGABYTE));
    let file = contents("/Filter/FlateDecode", &content);
    let limits = Limits::default().with_total(32 * MEGABYTE);
    let source = SourcePdf::with_limits(&file, limits).unwrap();
    let imports = |pdf: &mut Document| {
        let options = [false, true].into_iter().flat_map(|group| {
            [
                PageBox::Media,
                PageBox::Crop,
                PageBox::Bleed,
                PageBox::Trim,
                PageBox::Art,
            ]
            .map(|page_box| Import {
                page_box,
                group,
                links: false,
            })
        });
        let results = options.map(|options| pdf.import_page_with(&source, 1, options));
        results.collect::<Vec<_>>()
    };
    for _ in 0..2 {
        // Each document starts with the whole limit.
        let mut pdf = Document::new(CreationDate::new(2024, 1, 1, 0, 0, 0).unwrap());
        let results = imports(&mut pdf);
        assert!(results[..7].iter().all(Result::is_ok));
        assert!(matches!(results[9], Err(Error::LimitExceeded)));
    }
}

#[test]
fn deep_values_and_wrong_tables_are_refused() {
    // The error reaches the caller, and the stack of a small thread is enough.
    for (open, close) in [("[", "]"), ("<</A", ">>"), ("(", ")")] {
        let value = format!("{}{}", open.repeat(100_000), close.repeat(100_000));
        let file = Builder::new("", &[value.into_bytes()]).table();
        let refused = SourcePdf::from_bytes(&file).is_err();
        // A string of brackets is one flat value.
        assert_eq!(refused, open != "(", "{open}");
    }
    let good = String::from_utf8(contents("", b"x")).unwrap();
    assert!(SourcePdf::from_bytes(good.as_bytes()).is_ok());
    for table in ["0 -1", "4294967295 5", "-5 5", "0 99999999999999999999"] {
        let file = good.replace("xref\n0 5", &format!("xref\n{table}"));
        assert!(SourcePdf::from_bytes(file.as_bytes()).is_err(), "{table}");
    }
    let start = good.rfind("xref\n0 5").unwrap();
    for entry in [format!("/Prev {start}"), format!("/XRefStm {start}")] {
        let file = good.replace("/Root", &format!("{entry}/Root"));
        assert!(SourcePdf::from_bytes(file.as_bytes()).is_ok(), "{entry}");
    }
    for entry in ["/Prev -1", "/Prev 99999999"] {
        let file = good.replace("/Root", &format!("{entry}/Root"));
        assert!(SourcePdf::from_bytes(file.as_bytes()).is_err(), "{entry}");
    }
}
