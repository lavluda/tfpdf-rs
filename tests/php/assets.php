<?php

// Writes the small images and template PDFs that the cases use.

function png_chunk(string $type, string $data): string
{
    return pack('N', strlen($data)).$type.$data.pack('N', crc32($type.$data));
}

/** @param callable(int, int): string $pixel the bytes of one pixel */
function png(int $w, int $h, int $depth, int $type, callable $pixel, string $extra = '', int $interlace = 0): string
{
    $size = strlen($pixel(0, 0));
    $rows = '';
    $previous = str_repeat("\0", $w * $size);
    for ($y = 0; $y < $h; $y++) {
        $row = '';
        for ($x = 0; $x < $w; $x++) {
            $row .= $pixel($x, $y);
        }
        // Use the filters None, Sub and Up in turn.
        $filter = $y % 3;
        $rows .= chr($filter);
        for ($i = 0; $i < strlen($row); $i++) {
            $before = [0, $i >= $size ? ord($row[$i - $size]) : 0, ord($previous[$i])][$filter];
            $rows .= chr((ord($row[$i]) - $before) & 255);
        }
        $previous = $row;
    }
    $data = str_split(gzcompress($rows), 60);

    return "\x89PNG\r\n\x1a\n"
        .png_chunk('IHDR', pack('NNCCCCC', $w, $h, $depth, $type, 0, 0, $interlace))
        .png_chunk('tEXt', "Comment\0fixture").$extra
        .implode('', array_map(fn ($part) => png_chunk('IDAT', $part), $data))
        .png_chunk('IEND', '');
}

function write_images(string $dir): void
{
    $rgb = fn ($x, $y) => chr($x * 20).chr($y * 25).chr(200 - $x * 10);
    $palette = png_chunk('PLTE', "\xff\0\0\0\xff\0\0\0\xff\xff\xff\0");
    $index = fn ($x, $y) => chr(($x + $y) % 4);
    $files = [
        'rgb.png' => png(12, 8, 8, 2, $rgb),
        'rgba.png' => png(12, 8, 8, 6, fn ($x, $y) => $rgb($x, $y).chr($x * 21)),
        'gray.png' => png(9, 6, 8, 0, fn ($x, $y) => chr($x * 25 + $y)),
        'gray-alpha.png' => png(9, 6, 8, 4, fn ($x, $y) => chr($x * 25).chr(255 - $y * 40)),
        'palette.png' => png(8, 8, 8, 3, $index, $palette),
        'palette-transparent.png' => png(8, 8, 8, 3, $index, $palette.png_chunk('tRNS', "\xff\x80\0")),
        'rgb-color-key.png' => png(12, 8, 8, 2, $rgb, png_chunk('tRNS', "\0\x14\0\x19\0\xbe")),
        'gray-color-key.png' => png(9, 6, 8, 0, fn ($x, $y) => chr($x * 25 + $y), png_chunk('tRNS', "\0\x19")),
        'interlaced.png' => png(4, 4, 8, 2, $rgb, '', 1),
        'deep.png' => png(4, 4, 16, 2, fn ($x, $y) => str_repeat(chr($x), 6)),
        'not-an-image.png' => 'plain text',
    ];
    foreach ($files as $name => $bytes) {
        file_put_contents("$dir/$name", $bytes);
    }
    $image = imagecreatetruecolor(16, 10);
    for ($x = 0; $x < 16; $x++) {
        imageline($image, $x, 0, $x, 9, imagecolorallocate($image, $x * 16, 80, 255 - $x * 16));
    }
    imagejpeg($image, "$dir/rgb.jpg", 90);
}

/** @param array<int, string> $objects */
function classic_pdf(string $version, array $objects): string
{
    $out = "%PDF-$version\n%\xe2\xe3\xcf\xd3\n";
    $offsets = [];
    foreach ($objects as $id => $body) {
        $offsets[$id] = strlen($out);
        $out .= "$id 0 obj\n$body\nendobj\n";
    }
    $start = strlen($out);
    $size = count($objects) + 1;
    $out .= "xref\n0 $size\n0000000000 65535 f \n";
    foreach ($offsets as $offset) {
        $out .= sprintf("%010d 00000 n \n", $offset);
    }

    return $out."trailer\n<</Size $size/Root 1 0 R>>\nstartxref\n$start\n%%EOF\n";
}

/** The same objects, with every object that is not a stream inside an object stream. */
function modern_pdf(string $version, array $objects): string
{
    $out = "%PDF-$version\n%\xe2\xe3\xcf\xd3\n";
    $container = count($objects) + 1;
    $xref = $container + 1;
    $entries = [0 => [0, 0, 65535]];
    $index = $bodies = '';
    $packed = 0;
    foreach ($objects as $id => $body) {
        if (str_contains($body, 'stream')) {
            $entries[$id] = [1, strlen($out), 0];
            $out .= "$id 0 obj\n$body\nendobj\n";
        } else {
            $entries[$id] = [2, $container, $packed++];
            $index .= $id.' '.strlen($bodies).' ';
            $bodies .= $body."\n";
        }
    }
    $entries[$container] = [1, strlen($out), 0];
    $out .= "$container 0 obj\n".pdf_stream("/Type/ObjStm/N $packed/First ".strlen($index), $index.$bodies)."\nendobj\n";
    $start = strlen($out);
    $entries[$xref] = [1, $start, 0];
    ksort($entries);
    $table = implode('', array_map(fn ($entry) => pack('CNn', ...$entry), $entries));
    $size = $xref + 1;
    $out .= "$xref 0 obj\n".pdf_stream("/Type/XRef/Size $size/W[1 4 2]/Root 1 0 R", $table)."\nendobj\n";

    return $out."startxref\n$start\n%%EOF\n";
}

function pdf_stream(string $dict, string $data, bool $compress = true): string
{
    $data = $compress ? gzcompress($data) : $data;

    return '<<'.$dict.($compress ? '/Filter/FlateDecode' : '').'/Length '.strlen($data).">>\nstream\n$data\nendstream";
}

function write_templates(string $dir): void
{
    $font = '<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>';
    $image = pdf_stream('/Type/XObject/Subtype/Image/Width 2/Height 2/ColorSpace/DeviceRGB/BitsPerComponent 8', "\xff\0\0\0\xff\0\0\0\xff\xff\xff\0");
    $resources = '<</Font<</F1 4 0 R>>/XObject<</Im1 5 0 R>>/ExtGState<</GS1<</ca 0.5/Type/ExtGState>>>>/Properties<</Note<</S(a\)b)/H<414243>/B true/N null>>>>>>';

    // Two pages: the first inherits its box and resources and has two content streams.
    $plain = [
        1 => '<</Type/Catalog/Pages 2 0 R>>',
        2 => "<</Type/Pages/Count 2/Kids[3 0 R 6 0 R]/MediaBox[0 0 595.276 841.89]/Resources $resources>>",
        3 => '<</Type/Page/Parent 2 0 R/Contents[7 0 R 8 0 R]>>',
        4 => $font,
        5 => $image,
        6 => '<</Type/Page/Parent 2 0 R/MediaBox[0 0 841.89 595.276]/Contents 9 0 R/Resources<</Font<</F1 4 0 R>>>>>>',
        7 => pdf_stream('', "q 0.9 0.95 1 rg 20 20 555 801 re f Q\n"),
        8 => pdf_stream('', "/GS1 gs q 100 0 0 100 50 650 cm /Im1 Do Q\nBT /F1 18 Tf 60 600 Td (Template one) Tj ET", false),
        9 => pdf_stream('', 'BT /F1 18 Tf 60 500 Td (Template two) Tj ET'),
    ];
    file_put_contents("$dir/template-1.4.pdf", classic_pdf('1.4', $plain));
    file_put_contents("$dir/template-1.5-classic.pdf", classic_pdf('1.5', $plain));
    file_put_contents("$dir/template-1.5-object-streams.pdf", modern_pdf('1.5', $plain));

    // Rotated pages and a crop box that does not start at zero.
    $page = fn ($extra) => "<</Type/Page/Parent 2 0 R/MediaBox[0 0 400 600]/Resources<</Font<</F1 8 0 R>>>>/Contents 9 0 R$extra>>";
    $boxes = [
        1 => '<</Type/Catalog/Pages 2 0 R>>',
        2 => '<</Type/Pages/Count 5/Kids[3 0 R 4 0 R 5 0 R 6 0 R 7 0 R]>>',
        3 => $page('/CropBox[30.5 40.25 370.5 560.75]'),
        4 => $page('/Rotate 90'),
        5 => $page('/Rotate 180'),
        6 => $page('/Rotate 270'),
        7 => $page('/Rotate 90/CropBox[30.5 40.25 370.5 560.75]'),
        8 => $font,
        9 => pdf_stream('', 'BT /F1 24 Tf 50 300 Td (Boxes) Tj ET'),
    ];
    file_put_contents("$dir/template-1.6.pdf", classic_pdf('1.6', $boxes));
}
