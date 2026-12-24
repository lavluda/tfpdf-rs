<?php

// Writes the extra images and PDFs of the tFPDF 1.33 cases. It never touches the files of assets.php.

/** A baseline JPEG in which each 8 x 8 block has one flat value per channel. */
function flat_jpeg(int $channels, int $columns, int $rows, callable $level): string
{
    $segment = fn (int $marker, string $data) => "\xff".chr($marker).pack('n', strlen($data) + 2).$data;
    $components = $scan = '';
    for ($i = 1; $i <= $channels; $i++) {
        $components .= chr($i)."\x11\0";
        $scan .= chr($i)."\0";
    }
    // Twelve DC sizes with 4 bits each, and one AC code of 1 bit: end of block.
    $dc = "\0\0\0\0\x0c".str_repeat("\0", 12).implode('', array_map('chr', range(0, 11)));
    $ac = "\x10\x01".str_repeat("\0", 15)."\0";
    $bits = '';
    $previous = array_fill(0, $channels, 0);
    for ($y = 0; $y < $rows; $y++) {
        for ($x = 0; $x < $columns; $x++) {
            for ($i = 0; $i < $channels; $i++) {
                $value = $level($x, $y, $i) - 128;
                $step = $value - $previous[$i];
                $previous[$i] = $value;
                $size = $step === 0 ? 0 : strlen(decbin(abs($step)));
                $bits .= sprintf('%04b', $size);
                $bits .= $size ? sprintf("%0{$size}b", $step > 0 ? $step : $step + (1 << $size) - 1) : '';
                $bits .= '0';
            }
        }
    }
    $bits = str_pad($bits, (int) ceil(strlen($bits) / 8) * 8, '1');
    $data = implode('', array_map(fn ($byte) => $byte === '11111111' ? "\xff\0" : chr(bindec($byte)), str_split($bits, 8)));

    // The quantiser 8 makes one step of the DC value one level.
    return "\xff\xd8".$segment(0xDB, "\0".str_repeat("\x08", 64))
        .$segment(0xC0, "\x08".pack('nn', $rows * 8, $columns * 8).chr($channels).$components)
        .$segment(0xC4, $dc).$segment(0xC4, $ac)
        .$segment(0xDA, chr($channels).$scan."\0\x3f\0").$data."\xff\xd9";
}

/** @param list<string> $rows unfiltered rows */
function raw_png(int $w, int $h, int $depth, int $type, array $rows, string $extra = '', int $interlace = 0): string
{
    $data = implode('', array_map(fn ($row) => "\0".$row, $rows));

    return "\x89PNG\r\n\x1a\n".png_chunk('IHDR', pack('NNCCCCC', $w, $h, $depth, $type, 0, 0, $interlace)).$extra
        .png_chunk('IDAT', gzcompress($data)).png_chunk('IEND', '');
}

/** The rows of the seven Adam7 passes. @param callable(int, int): string $pixel */
function adam7_rows(int $w, int $h, callable $pixel): array
{
    $rows = [];
    foreach ([[0, 0, 8, 8], [4, 0, 8, 8], [0, 4, 4, 8], [2, 0, 4, 4], [0, 2, 2, 4], [1, 0, 2, 2], [0, 1, 1, 2]] as [$left, $top, $right, $down]) {
        for ($y = $top; $y < $h && $left < $w; $y += $down) {
            $row = '';
            for ($x = $left; $x < $w; $x += $right) {
                $row .= $pixel($x, $y);
            }
            $rows[] = $row;
        }
    }

    return $rows;
}

function gif(int $colors, bool $transparent = false, bool $interlaced = false, int $shift = 0): string
{
    $image = imagecreate(14, 9);
    for ($i = 0; $i < $colors; $i++) {
        imagecolorallocate($image, $i * 37 % 256, 255 - $i * 11 % 256, $i * 5);
    }
    for ($y = 0; $y < 9; $y++) {
        for ($x = 0; $x < 14; $x++) {
            imagesetpixel($image, $x, $y, ($x + $y * 2 + $shift) % $colors);
        }
    }
    if ($transparent) {
        imagecolortransparent($image, 1);
    }
    imageinterlace($image, $interlaced);
    ob_start();
    imagegif($image);

    return ob_get_clean();
}

/** Splits a GIF without extensions into its header with the palette and its image. */
function gif_parts(string $gif): array
{
    $head = 13 + 3 * (2 << (ord($gif[10]) & 7));

    return [substr($gif, 0, $head), substr($gif, $head, -1)];
}

function write_extra_images(string $dir): void
{
    $palette = png_chunk('PLTE', "\xff\0\0\0\xff\0\0\0\xff\xff\xff\0");
    $rgb = fn ($x, $y) => chr($x * 20).chr($y * 25).chr(200 - $x * 10);
    [$head, $first] = gif_parts(gif(4));
    [, $second] = gif_parts(gif(4, false, false, 2));
    $small = $first;
    $small = substr_replace($small, pack('vv', 3, 2), 1, 4);
    $files = [
        'gray.jpg' => flat_jpeg(1, 2, 1, fn ($x) => 60 + $x * 120),
        'cmyk.jpg' => flat_jpeg(4, 2, 2, fn ($x, $y, $i) => 40 + $i * 50 + $x * 20 - $y * 10),
        'gray-1-bit.png' => raw_png(10, 3, 1, 0, ["\xaa\x80", "\x55\x40", "\xff\xc0"]),
        'gray-4-bit.png' => raw_png(5, 2, 4, 0, ["\x01\x23\x40", "\xfe\xdc\xb0"]),
        'palette-2-bit.png' => raw_png(6, 2, 2, 3, ["\x1b\x10", "\xe4\xe0"], $palette),
        'palette-1-bit-transparent.png' => raw_png(8, 2, 1, 3, ["\xaa", "\x55"], png_chunk('PLTE', "\xff\0\0\0\xff\0").png_chunk('tRNS', "\xff\0")),
        'palette-half-transparent.png' => raw_png(4, 1, 8, 3, ["\0\1\2\3"], $palette.png_chunk('tRNS', "\x80\x40")),
        'palette-missing.png' => raw_png(4, 1, 8, 3, ["\0\1\2\3"]),
        'truncated.png' => substr(raw_png(4, 1, 8, 0, ["\0\1\2\3"]), 0, 45),
        'adam7.png' => raw_png(9, 7, 8, 2, adam7_rows(9, 7, $rgb), '', 1),
        'gray-16-bit.png' => raw_png(3, 2, 16, 0, ["\x00\x01\x80\x00\xff\xff", "\x12\x34\x56\x78\x9a\xbc"]),
        'rgba-16-bit.png' => raw_png(2, 1, 16, 6, ["\x00\x01\x80\x00\xff\xff\x40\x00\x12\x34\x56\x78\x9a\xbc\xff\xff"]),
        'plain.gif' => gif(4),
        'colors-20.gif' => gif(20),
        'transparent.gif' => gif(4, true),
        'interlaced.gif' => gif(4, false, true),
        'animated.gif' => $head.$first.$second.';',
        'offset-frame.gif' => substr_replace($head, pack('vv', 30, 20), 6, 4).$small.';',
        'not-a-gif.gif' => 'plain text',
        'png-named.jpg' => file_get_contents("$dir/rgb.png"),
    ];
    foreach ($files as $name => $bytes) {
        file_put_contents("$dir/$name", $bytes);
    }
}

function ascii85(string $data): string
{
    $out = '';
    foreach (str_split($data, 4) as $part) {
        $length = strlen($part);
        $value = unpack('N', str_pad($part, 4, "\0"))[1];
        $digits = '';
        for ($i = 0; $i < 5; $i++) {
            $digits = chr($value % 85 + 33).$digits;
            $value = intdiv($value, 85);
        }
        $out .= $length === 4 && $digits === '!!!!!' ? 'z' : substr($digits, 0, $length + 1);
    }

    return $out.'~>';
}

function write_source_pdfs(string $dir): void
{
    $font = '<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>';
    $text = fn (string $words) => "BT /F1 18 Tf 60 100 Td ($words) Tj ET";
    $document = function (array $pages, array $extra, string $catalog = '', string $version = '1.4') use ($font) {
        $kids = implode(' ', array_map(fn ($i) => (10 + $i).' 0 R', array_keys($pages)));
        $objects = [
            1 => "<</Type/Catalog/Pages 2 0 R$catalog>>",
            2 => '<</Type/Pages/Count '.count($pages)."/Kids[$kids]/MediaBox[0 0 400 600]/Resources<</Font<</F1 3 0 R>>>>>>",
            3 => $font,
        ];
        for ($id = 4; $id < 10; $id++) {
            $objects[$id] = $extra[$id] ?? 'null';
        }
        foreach ($pages as $i => $entries) {
            $objects[10 + $i] = "<</Type/Page/Parent 2 0 R$entries>>";
        }

        return classic_pdf($version, $objects);
    };
    $body = '/Contents 4 0 R';
    $all = '/CropBox[20 30 380 570]/BleedBox[25 35 375 565]/TrimBox[40 50 360 550]/ArtBox[60.5 70.25 340.5 530.75]';
    $files = [
        'source-boxes.pdf' => $document([
            $body.$all, $body.$all.'/Rotate 90', $body.$all.'/Rotate 180', $body.$all.'/Rotate 270',
            $body.'/TrimBox[40 50 360 550]', $body.'/Rotate -90', $body.'/Rotate 450', $body.'/MediaBox[400 600 0 0]', $body.'/MediaBox[-50 -20 350 580]',
            $body.'/CropBox[-100 -100 900 900]', '', '/Contents[]', $body.'/Rotate 360', $body.'/MediaBox[0 0 100 600]/UserUnit 2',
        ], [4 => pdf_stream('', $text('Boxes'))]),
        'source-filters.pdf' => $document([
            '/Contents 4 0 R', '/Contents[4 0 R]', '/Contents 5 0 R', '/Contents[4 0 R 5 0 R 6 0 R 7 0 R]', '/Contents 6 0 R', '/Contents 8 0 R', '/Contents[8 0 R 7 0 R]', '/Contents 9 0 R',
        ], [
            4 => pdf_stream('', $text('Flate')),
            5 => '<</Filter/ASCIIHexDecode/Length '.(strlen(bin2hex($text('Hex'))) + 1).">>\nstream\n".bin2hex($text('Hex')).">\nendstream",
            6 => '<</Filter[/ASCII85Decode/FlateDecode]/Length '.strlen($data = ascii85(gzcompress($text('Two filters')))).">>\nstream\n$data\nendstream",
            7 => pdf_stream('', $text('No filter'), false),
            8 => "<</Filter/UnknownDecode/Length 4>>\nstream\nabcd\nendstream",
            9 => '[4 0 R 7 0 R]',
        ]),
        'source-version.pdf' => $document([$body], [4 => pdf_stream('', $text('Version'))], '/Version/1.7'),
    ];
    $annotation = fn (string $rect, string $rest) => "<</Type/Annot/Subtype/Link/Rect[$rect]$rest>>";
    $uri = fn (string $address) => "/A<</S/URI/URI($address)>>";
    $annotations = implode('', [
        $annotation('60 90 160 120', '/Border[0 0 2]/C[1 0 0]/H/I/P 10 0 R/NM(name)/M(D:20240101)/F 4'.$uri('https://example.org/a?b=\\(c\\)')),
        $annotation('200 300 100 250', '/QuadPoints[100 300 200 300 100 250 200 250]/BS 5 0 R'.$uri('https://example.org/quad')),
        $annotation('10 10 50 50', '/A<</S/URI/URI<68747470733a2f2f6578616d706c652e6f72672f686578>>>'),
        $annotation('10 60 50 90', '/Dest[10 0 R/Fit]'),
        $annotation('10 100 50 130', '/A<</S/GoTo/D[10 0 R/Fit]>>'),
        $annotation('10 140 10 180', $uri('https://example.org/no-width')),
        '<</Type/Annot/Subtype/Text/Rect[10 200 30 220]/Contents(note)>>',
    ]);
    $files['source-links.pdf'] = $document([
        $body."/Annots[$annotations]", $body."/Annots[$annotations]/Rotate 90/CropBox[20 30 380 570]", $body."/Annots[$annotations]/Rotate 180", $body."/Annots[$annotations]/Rotate 270/CropBox[20 30 380 570]",
        $body."/Annots[$annotations]/CropBox[20 30 380 570]",
    ], [4 => pdf_stream('', $text('Links')), 5 => '<</W 1/S/U/D[3 6 0 R]>>', 6 => '2']);

    // The page tree has two levels. The inner nodes hold the inherited entries.
    $files['source-page-tree.pdf'] = classic_pdf('1.3', [
        1 => '<</Type/Catalog/Pages 2 0 R>>',
        2 => '<</Type/Pages/Count 3/Kids[3 0 R 5 0 R]/MediaBox[0 0 300 400]/Resources<</Font<</F1 9 0 R>>>>>>',
        3 => '<</Type/Pages/Parent 2 0 R/Count 2/Kids[4 0 R 6 0 R]/Rotate 90/CropBox[10 10 290 390]>>',
        4 => '<</Type/Page/Parent 3 0 R/Contents 7 0 R>>',
        5 => '<</Type/Page/Parent 2 0 R/Contents 7 0 R>>',
        6 => '<</Type/Page/Parent 3 0 R/Rotate 0/MediaBox[0 0 200 200]/Contents 8 0 R/Resources<<>>>>',
        7 => pdf_stream('', $text('Tree')),
        8 => pdf_stream('', '0 0 50 50 re f'),
        9 => $font,
    ]);
    $files['source-damaged.pdf'] = "%PDF-1.4\nno table here\n%%EOF\n";
    foreach ($files as $name => $bytes) {
        file_put_contents("$dir/$name", $bytes);
    }
}
