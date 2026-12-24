<?php

// The cases: a name, options and a list of calls. A call is [name, arguments...].

const LOREM = 'The quick brown fox jumps over the lazy dog, then it rests (for a while) near the river\\bank. ';
const DEJAVU = ['AddFont', 'DejaVu', '', 'DejaVuSans.ttf', true];

function bytes(string $bytes): array
{
    return ['bytes_hex' => bin2hex($bytes)];
}

function cases(): array
{
    return [
        ...text_cases(), ...cell_cases(), ...multi_cell_cases(), ...write_cases(), ...hook_cases(),
        ...drawing_cases(), ...image_cases(), ...page_cases(), ...template_cases(), ...document_cases(),
        ...error_cases(), ...random_cases(),
    ];
}

function text_cases(): array
{
    $styles = [];
    foreach ([['Courier', ''], ['Courier', 'BI'], ['Helvetica', ''], ['Helvetica', 'B'], ['helvetica', 'I'], ['Arial', 'IB'], ['Times', ''], ['Times', 'B'], ['Times', 'I'], ['Times', 'BI'], ['Symbol', 'B'], ['ZapfDingbats', '']] as $i => [$family, $style]) {
        array_push($styles, ['SetFont', $family, $style, 9 + $i / 2], ['GetStringWidth', 'Sample 123'], ['Text', 15, 20 + $i * 8, 'Sample 123']);
    }

    return [
        'text-core-fonts' => ['calls' => [['AddPage'], ...$styles]],
        'text-core-escapes' => ['calls' => [
            ['AddPage'], ['SetFont', 'Helvetica', '', 12],
            ['Text', 10, 10, 'a (b) \\ c'], ['Text', 10, 20, "tab\tline\nreturn\rend"], ['Text', 10, 30, ''],
            ['Cell', 60, 8, "cell (b) \\ tab\tline\nreturn\rend", 0, 1],
        ]],
        'text-core-bytes' => ['note' => 'Bytes above 127 go to the page as they are. No conversion from UTF-8 takes place.', 'calls' => [
            ['AddPage'], ['SetFont', 'Times', '', 14],
            ['Text', 10, 10, bytes("caf\xe9 \x80 \xdf")], ['GetStringWidth', bytes("caf\xe9 \x80 \xdf")],
            ['Text', 10, 20, 'café'], ['GetStringWidth', 'café'],
        ]],
        'text-core-zero-string' => ['note' => 'The string "0" measures 0 in a core font. "00" does not.', 'calls' => [
            ['AddPage'], ['SetFont', 'Helvetica', '', 12], ['GetStringWidth', '0'], ['GetStringWidth', '00'], ['GetStringWidth', ''],
            ['Cell', 40, 8, '0', 1, 1, 'C'], ['Cell', 40, 8, '0', 1, 1, 'R'], ['Cell', 40, 8, '00', 1, 1, 'R'], ['MultiCell', 40, 8, '0 0 0', 0, 'R'],
        ]],
        'text-unicode' => ['calls' => [
            ['AddPage'], DEJAVU, ['SetFont', 'DejaVu', '', 12],
            ...array_merge(...array_map(null, array_map(fn ($text, $i) => ['Text', 15, 20 + 10 * $i, $text], $texts = [
                'Plain (text) \\ here', 'Crème brûlée, Übergröße, żółć', 'Съешь же ещё этих булок', 'שלום עולם', 'Ελληνικά', '€ “quotes” … – —',
            ], array_keys($texts)), array_map(fn ($text) => ['GetStringWidth', $text], $texts))),
        ]],
        'text-unicode-escapes' => ['note' => 'The bytes of the UTF-16 text are escaped, not the characters.', 'calls' => [
            ['AddPage'], DEJAVU, ['SetFont', 'DejaVu', '', 12],
            ['Text', 10, 10, "\u{0128}\u{0129}\u{015C}\u{010D}\u{010A}\u{0109}\u{0428}\u{040A}"],
            ['Cell', 60, 8, "\u{0128}\u{0129}\u{015C}\u{010D}\u{010A}\u{0109}\u{0428}\u{040A}", 0, 1],
        ]],
        'text-unicode-missing' => ['note' => 'Characters without a glyph keep their code in the text and measure 0.', 'calls' => [
            ['AddPage'], DEJAVU, ['SetFont', 'DejaVu', '', 12],
            ['GetStringWidth', '中'], ['GetStringWidth', "\u{1F600}"], ['GetStringWidth', "\u{20000}"], ['GetStringWidth', 'a中b'], ['GetStringWidth', '0'],
            ['Text', 10, 10, 'a中b'], ['Text', 10, 20, "x\u{1F600}y"], ['Cell', 40, 8, '中文', 1, 1, 'C'], ['MultiCell', 20, 6, '中文 中文 abc def ghi 中文 xyz'],
        ]],
        'text-unicode-zero-width' => ['note' => 'Combining marks and the zero width space.', 'calls' => [
            ['AddPage'], DEJAVU, ['SetFont', 'DejaVu', '', 12],
            ['GetStringWidth', "e\u{0301}"], ['GetStringWidth', "\u{200B}"], ['Text', 10, 10, "e\u{0301}a\u{200B}b"],
        ]],
        'text-font-switches' => ['calls' => [
            DEJAVU, ['SetFont', 'DejaVu', '', 11], ['AddPage'],
            ['Text', 10, 10, 'one'], ['SetFont', 'dejavu', '', 11], ['Text', 10, 20, 'same font, no new operator'],
            ['SetFont', 'Arial', '', 11], ['SetFont', 'Arial', '', 11], ['SetFont', 'Helvetica', '', 11],
            ['SetFont', 'DejaVu', '', 10.5], ['SetFont', '', '', 9], ['SetFont', 'Times'], DEJAVU, ['Text', 10, 30, 'end'], ['AddPage'], ['Text', 10, 10, 'next page'],
        ]],
        'text-colors' => ['calls' => [
            ['AddPage'], ['SetFont', 'Helvetica', '', 12], ['Text', 10, 10, 'default'],
            ['SetTextColor', 0], ['Text', 10, 20, 'black'], ['SetTextColor', 255, 0, 10], ['Text', 10, 30, 'red'],
            ['SetFillColor', 255, 0, 10], ['Text', 10, 40, 'same as the fill color'], ['SetTextColor', 0, 0, 0], ['SetFillColor', 0, 0, 0], ['Text', 10, 50, 'both black'],
            ['SetTextColor', 128], ['Cell', 40, 8, 'gray'], ['SetDrawColor', 1, 2, 3], ['SetDrawColor', 0, 0, 0], ['SetDrawColor', 77], ['AddPage'], ['Text', 10, 10, 'kept'],
        ]],
        'text-underline' => ['optional' => true, 'calls' => [
            ['AddPage'], DEJAVU, ['SetFont', 'Helvetica', 'U', 12], ['Text', 10, 10, 'under line'], ['Cell', 40, 8, 'cell', 0, 1, 'C'],
            ['SetFont', 'DejaVu', 'U', 12], ['Text', 10, 40, 'żółć'], ['MultiCell', 40, 6, LOREM], ['AddPage'], ['Text', 10, 10, 'kept'],
        ]],
        'font-size' => ['optional' => true, 'calls' => [
            ['AddPage'], ['SetFont', 'Helvetica', '', 12], ['SetFontSize', 14], ['SetFontSize', 14], ['Text', 10, 10, 'x'], ['GetStringWidth', 'x'],
        ]],
    ];
}

function cell_cases(): array
{
    $cells = function (array $font) {
        $calls = [['AddPage'], ...$font];
        foreach ([0, 1, 'L', 'T', 'R', 'B', 'LR', 'LTRB', 'TB', ''] as $i => $border) {
            foreach (['L', 'C', 'R'] as $j => $align) {
                $calls[] = ['Cell', 40 + $i, 7.3, "b$i $align", $border, $j === 2 ? 1 : 0, $align, ($i + $j) % 2 === 0];
            }
        }

        return $calls;
    };

    return [
        'cell-core' => ['calls' => $cells([['SetFont', 'Helvetica', '', 10], ['SetFillColor', 220, 230, 240]])],
        'cell-unicode' => ['calls' => $cells([DEJAVU, ['SetFont', 'DejaVu', '', 10], ['SetFillColor', 220, 230, 240], ['SetTextColor', 10, 20, 30]])],
        'cell-position' => ['calls' => [
            ['AddPage'], ['SetFont', 'Helvetica', '', 10], ['SetXY', 30, 30],
            ['Cell', 20, 5, 'right', 1, 0], ['Cell', 20, 5, 'below', 1, 2], ['Cell', 20, 9, 'next line', 1, 1], ['Ln'], ['Cell', 20, 5, 'after Ln'], ['Ln', 12.5], ['Cell', 20], ['Cell', 20, 0, 'no height'],
        ]],
        'cell-zero-width' => ['note' => 'Width 0 reaches the right margin.', 'calls' => [
            ['AddPage'], DEJAVU, ['SetFont', 'DejaVu', '', 10], ['SetX', 50], ['Cell', 0, 6, 'to the margin', 1, 1, 'R'], ['Cell', 0, 6, 'centred', 1, 1, 'C'],
            ['SetRightMargin', 0], ['Cell', 0, 6, 'no margin', 1, 1, 'C'],
        ]],
        'cell-empty' => ['calls' => [
            ['AddPage'], ['SetFont', 'Helvetica', '', 10], ['Cell', 30, 6, '', 0, 1], ['Cell', 30, 6, '', 1, 1], ['Cell', 30, 6, '', 'B', 1], ['Cell', 30, 6, '', 0, 1, '', true], ['Cell', 30, 6, ' ', 0, 1],
        ]],
        'cell-overflow' => ['calls' => [
            ['AddPage'], DEJAVU, ['SetFont', 'DejaVu', '', 12], ...array_map(fn ($align) => ['Cell', 15, 6, 'wider than its cell', 1, 1, $align], ['L', 'C', 'R']),
        ]],
        'cell-link' => ['calls' => [
            ['AddPage'], DEJAVU, ['SetFont', 'DejaVu', '', 10], ['Cell', 50, 8, 'left link', 0, 1, 'L', false, 'https://example.org/a?b=(c)&d=\\e'],
            ['Cell', 50, 8, 'right link', 1, 1, 'R', true, 'https://example.org/right'], ['Cell', 50, 8, '', 1, 1, 'R', false, 'https://example.org/none'],
            ['SetFont', 'Helvetica', '', 12], ['Cell', 50, 8, 'core', 0, 1, 'C', false, 'https://example.org/core'],
            ['AddPage', 'L', [100, 150]], ['Cell', 50, 8, 'page two', 0, 1, 'L', false, 'https://example.org/two'],
        ]],
        'cell-page-break' => ['calls' => [
            ['AddPage'], ['SetFont', 'Helvetica', '', 12], ['SetLeftMargin', 20], ['SetXY', 60, 269], ['GetX'],
            ['Cell', 40, 7, 'fits', 1, 2], ['PageNo'], ['Cell', 40, 7, 'breaks', 1, 2], ['PageNo'], ['GetX'], ['GetY'],
            ['SetAutoPageBreak', false], ['SetXY', 20, 294], ['Cell', 40, 7, 'no break', 1, 1], ['PageNo'],
            ['SetAutoPageBreak', true, 30], ['SetXY', 20, 260.5], ['Cell', 40, 7, 'margin 30', 1, 1], ['PageNo'],
        ]],
        'cell-lowercase-align' => ['note' => 'Unknown align values, and J, are left aligned.', 'calls' => [
            ['AddPage'], ['SetFont', 'Helvetica', '', 12], ['Cell', 40, 7, 'c', 1, 1, 'c'], ['Cell', 40, 7, 'J', 1, 1, 'J'],
        ]],
    ];
}

function multi_cell_cases(): array
{
    $all = [];
    $fonts = ['core' => [['SetFont', 'Helvetica', '', 11]], 'unicode' => [DEJAVU, ['SetFont', 'DejaVu', '', 11]]];
    foreach ($fonts as $kind => $font) {
        $text = $kind === 'core' ? LOREM : LOREM.'Съешь же ещё этих мягких булок. ';
        foreach (['J', 'L', 'C', 'R'] as $align) {
            $all["multicell-$kind-$align"] = ['calls' => [
                ['AddPage'], ...$font, ['MultiCell', 70, 5.5, str_repeat($text, 2), 0, $align], ['GetX'], ['GetY'],
                ['SetX', 90], ['MultiCell', 0, 5, $text."\nSecond paragraph.\n\n".$text, 1, $align],
            ]];
        }
        $all["multicell-$kind-borders"] = ['calls' => [
            ['AddPage'], ...$font, ['SetFillColor', 230, 230, 200],
            ...array_map(fn ($border) => ['MultiCell', 60, 5, $text, $border, 'J', true], [0, 1, 'LTRB', 'T', 'B', 'LR', 'TB', '']),
            ...array_map(fn ($border) => ['MultiCell', 60, 5, 'one line', $border, 'L'], [1, 'T', 'B', 'LTRB']),
        ]];
        $all["multicell-$kind-long-word"] = ['calls' => [
            ['AddPage'], ...$font, ['MultiCell', 30, 5, 'Donaudampfschifffahrtsgesellschaftskapitän'],
            ['MultiCell', 30, 5, 'a Donaudampfschifffahrtsgesellschaft b c d e f g'], ['MultiCell', 1, 5, 'abc'], ['MultiCell', 2.2, 5, 'a b'],
        ]];
        $all["multicell-$kind-newlines"] = ['calls' => [
            ['AddPage'], ...$font, ['MultiCell', 60, 5, "one trailing\n", 1], ['GetY'], ['MultiCell', 60, 5, "three trailing\n\n\n", 1], ['GetY'],
            ['MultiCell', 60, 5, "\nleading", 1], ['MultiCell', 60, 5, "\n", 1], ['GetY'], ['MultiCell', 60, 5, "windows\r\nline", 1], ['MultiCell', 60, 5, '', 1], ['GetY'],
            ['MultiCell', 60, 5, 'double  spaces   and a trailing space at the end of  a line ', 1], ['MultiCell', 60, 5, "justified line that is wrapped once\nand a hard break", 0, 'J'],
        ]];
        $all["multicell-$kind-page-break"] = ['note' => 'Justified text that crosses a page.', 'calls' => [
            ['AddPage'], ...$font, ['SetTextColor', 90, 0, 0], ['SetXY', 40, 250], ['MultiCell', 80, 6, str_repeat($text, 5), 'LR', 'J'], ['PageNo'], ['GetX'], ['GetY'],
        ]];
    }

    return $all;
}

function write_cases(): array
{
    $all = [];
    foreach (['core' => [['SetFont', 'Times', '', 12]], 'unicode' => [DEJAVU, ['SetFont', 'DejaVu', '', 12]]] as $kind => $font) {
        $all["write-$kind"] = ['calls' => [
            ['AddPage'], ...$font, ['Write', 6, 'Start. '], ['GetX'], ['Write', 6, str_repeat(LOREM, 3)], ['GetX'], ['GetY'],
            ['Write', 6, "Line\nbreak\n"], ['GetX'], ['Write', 6, ' '], ['GetX'], ['Write', 6, ''], ['Write', 0, '87%'], ['Write', 6, "a\r\nb"],
        ]];
        $all["write-$kind-long-word"] = ['calls' => [
            ['AddPage'], ...$font, ['SetRightMargin', 150], ['Write', 6, 'ab '], ['Write', 6, 'Donaudampfschifffahrtsgesellschaft'], ['GetX'], ['GetY'],
            ['Ln', 10], ['Write', 6, 'Donaudampfschifffahrtsgesellschaft und mehr'],
        ]];
        $all["write-$kind-page-break"] = ['calls' => [
            ['AddPage'], ...$font, ['SetXY', 50, 265], ['Write', 6, str_repeat(LOREM, 6)], ['PageNo'], ['GetX'], ['GetY'],
        ]];
        $all["write-$kind-link"] = ['calls' => [
            ['AddPage'], ...$font, ['Write', 6, 'See '], ['Write', 6, str_repeat('the linked words ', 9), 'https://example.org/write'], ['Write', 6, ' end'],
        ]];
    }

    return $all;
}

function hook_cases(): array
{
    $footer = [['SetFont', 'Helvetica', 'I', 8], ['SetTextColor', 200, 0, 0], ['SetDrawColor', 0, 0, 200], ['SetXY', 100, 285], ['Cell', 10, 20, 'Page {page}', 'T', 0, 'C']];
    $body = [DEJAVU, ['SetFont', 'DejaVu', '', 11]];

    return [
        'footer' => ['footer' => $footer, 'note' => 'The font and the colors of the page come back after the footer. A cell in the footer never breaks the page.', 'calls' => [
            ['AddPage'], ...$body, ['Text', 10, 10, 'first'], ['AddPage'], ['Text', 10, 10, 'second'], ['AddPage', 'L'], ['Text', 10, 10, 'third'],
        ]],
        'footer-page-break' => ['footer' => $footer, 'calls' => [
            ['AddPage'], ...$body, ['SetFillColor', 240, 240, 200], ['SetXY', 30, 240], ['MultiCell', 60, 6, str_repeat(LOREM, 5), 1, 'J', true], ['PageNo'], ['GetY'],
        ]],
        'footer-without-font' => ['footer' => $footer, 'note' => 'No font is active before the footer, so none is restored.', 'calls' => [['AddPage'], ['Rect', 10, 10, 5, 5], ['AddPage'], ['Rect', 10, 10, 5, 5]]],
        'columns-unicode' => ['page_break' => ['columns' => [10, 80, 150], 'top' => 30], 'calls' => [
            ['AddPage'], ...$body, ['SetXY', 10, 30], ['MultiCell', 50, 7, str_repeat(LOREM, 28), 0, 'L'], ['PageNo'], ['GetX'], ['GetY'],
        ]],
        'columns-core-justified' => ['page_break' => ['columns' => [10, 110], 'top' => 20], 'footer' => $footer, 'calls' => [
            ['AddPage'], ['SetFont', 'Helvetica', '', 12], ['SetXY', 10, 200], ['MultiCell', 80, 7, str_repeat(LOREM, 40), 1, 'J'], ['PageNo'], ['GetY'],
        ]],
        'columns-write' => ['page_break' => ['columns' => [10, 110], 'top' => 20], 'calls' => [
            ['AddPage'], ...$body, ['SetXY', 10, 262], ['Write', 6, str_repeat(LOREM, 5)], ['PageNo'], ['GetX'], ['GetY'],
        ]],
        'page-break-refused' => ['page_break' => ['accept' => false], 'calls' => [['AddPage'], ...$body, ['SetXY', 10, 285], ['MultiCell', 60, 6, LOREM, 0, 'L'], ['PageNo'], ['GetY']]],
        'page-break-template' => ['page_break' => ['template' => ['files/template-1.4.pdf', 1], 'top' => 40], 'footer' => $footer, 'note' => 'The hook adds a page with a template itself, keeps x, moves y and refuses the automatic page.', 'calls' => [
            ['AddPage'], ...$body, ['SetXY', 40, 250], ['MultiCell', 100, 6, str_repeat(LOREM, 14), 0, 'L'], ['PageNo'], ['GetX'], ['GetY'],
        ]],
    ];
}

function drawing_cases(): array
{
    return [
        'drawing' => ['calls' => [
            ['AddPage'], ['Line', 10, 10, 60.123, 47.456], ['SetLineWidth', 0.05], ['SetDrawColor', 150, 150, 150], ['Line', 0, 0, 210, 297],
            ['SetFillColor', 12, 200, 99], ['Rect', 20, 20, 30, 15], ['Rect', 20, 40, 30, 15, 'F'], ['Rect', 20, 60, 30, 15, 'DF'], ['Rect', 20, 80, 30, 15, 'FD'], ['Rect', 60, 80, -30, -15, 'F'], ['Rect', -5, -5, 0.001, 0.001],
            ['AddPage'], ['Line', 1, 1, 2, 2],
        ]],
        'drawing-before-page' => ['note' => 'Colors, line width and font set before the first page appear at its start.', 'calls' => [
            ['SetDrawColor', 10, 20, 30], ['SetFillColor', 40], ['SetTextColor', 50, 60, 70], ['SetLineWidth', 1], ['SetFont', 'Helvetica', 'B', 14], ['AddPage'], ['Cell', 40, 10, 'x', 1, 0, 'C', true],
        ]],
    ];
}

function image_cases(): array
{
    $good = ['rgb.png', 'rgba.png', 'gray.png', 'gray-alpha.png', 'palette.png', 'palette-transparent.png', 'rgb-color-key.png', 'gray-color-key.png', 'rgb.jpg'];
    $all = [];
    foreach ($good as $i => $file) {
        $all['image-'.strtr($file, '.', '-')] = ['calls' => [['AddPage'], ['Image', "files/$file", 20, 30.5, 40 + $i, 25, pathinfo($file, PATHINFO_EXTENSION)]]];
    }

    return $all + [
        'image-repeated' => ['note' => 'One file is stored once. The numbers follow the first use.', 'calls' => [
            ['AddPage'], ['Image', 'files/rgb.png', 10, 10, 20, 20], ['Image', 'files/rgba.png', 40, 10, 20, 20], ['Image', 'files/rgb.png', 70, 10, 33.3, 11.1], ['AddPage'], ['Image', 'files/rgba.png', -5, 200, 420, 420, 'png'],
        ]],
        'image-automatic-size' => ['optional' => true, 'note' => 'No size: 96 dots per inch. One size: the other keeps the ratio.', 'calls' => [
            ['AddPage'], ['Image', 'files/rgb.png', 10, 10], ['Image', 'files/rgb.png', 10, 30, 24], ['Image', 'files/rgb.png', 10, 60, 0, 24], ['Image', 'files/rgb.png', 10, 90, -72],
        ]],
        'image-flowing' => ['optional' => true, 'note' => 'Without y the image goes to the current position, moves y and can break the page.', 'calls' => [
            ['AddPage'], ['SetXY', 30, 250], ['Image', 'files/rgb.png', null, null, 20, 15], ['GetX'], ['GetY'], ['Image', 'files/rgb.png', 60, null, 20, 15], ['PageNo'], ['GetX'], ['GetY'],
        ]],
        'image-link' => ['optional' => true, 'calls' => [['AddPage'], ['Image', 'files/rgb.png', 10, 10, 20, 15, '', 'https://example.org/image']]],
    ];
}

function page_cases(): array
{
    $mark = [['Text', 10, 10, 'mark'], ['Cell', 0, 8, 'to the margin', 1, 1, 'R'], ['PageNo']];

    return [
        'page-sizes' => ['note' => 'For an array of sizes the orientation decides which side is the width.', 'calls' => [
            ['SetFont', 'Helvetica', '', 12], ['AddPage'], ...$mark, ['AddPage', 'L'], ...$mark, ['AddPage', 'P', 'A3'], ...$mark, ['AddPage', 'L', 'A5'], ...$mark,
            ['AddPage', 'P', 'Letter'], ...$mark, ['AddPage', '', 'legal'], ...$mark, ['AddPage', 'P', [200, 100]], ...$mark, ['AddPage', 'L', [100, 200]], ...$mark,
            ['AddPage', 'P', [841.0008, 1188.9986]], ...$mark, ['AddPage'], ...$mark,
        ]],
        'page-default-landscape' => ['document' => ['L', 'mm', 'A5'], 'calls' => [['SetFont', 'Helvetica', '', 12], ['AddPage'], ...$mark, ['AddPage', 'P'], ...$mark]],
        'page-unit-points' => ['optional' => true, 'document' => ['P', 'pt', [300, 400]], 'calls' => [['SetFont', 'Helvetica', '', 12], ['AddPage'], ['Text', 30, 30, 'mark'], ['Cell', 0, 20, 'cell', 1, 1, 'R']]],
        'page-margins' => ['calls' => [
            ['SetTopMargin', 25], ['SetLeftMargin', 33], ['SetRightMargin', 44], ['SetFont', 'Helvetica', '', 12], ['AddPage'], ['GetX'], ['GetY'], ['Cell', 0, 8, 'inside', 1, 1],
            ['SetLeftMargin', 50], ['GetX'], ['SetLeftMargin', 20], ['GetX'], ['SetTopMargin', 5], ['AddPage'], ['GetX'], ['GetY'],
        ]],
        'page-position' => ['calls' => [
            ['AddPage'], ['SetXY', 50, 60], ['GetX'], ['GetY'], ['SetXY', -20, -30], ['GetX'], ['GetY'], ['SetY', 40], ['GetX'], ['SetX', 0], ['GetX'], ['SetXY', 0, 0], ['GetX'], ['GetY'],
        ]],
        'page-none' => ['note' => 'A document without a page gets one.', 'calls' => []],
    ];
}

function template_cases(): array
{
    $page = fn (string $file, int $number) => [
        ['setSourceFile', "files/$file"], ['importPage', $number], ['UseImportedPage'],
    ];
    $two = fn (string $file) => [...$page($file, 1), ['SetFont', 'Helvetica', '', 12], ['Text', 20, 20, 'on top'], ...$page($file, 2), ['Text', 20, 20, 'on top'], ...$page($file, 1), ['Text', 20, 20, 'again']];
    $all = [
        'template-1.4' => ['calls' => $two('template-1.4.pdf')],
        'template-1.5-classic' => ['calls' => $two('template-1.5-classic.pdf')],
        'template-1.5-object-streams' => ['calls' => $two('template-1.5-object-streams.pdf'), 'recorded_with' => ['files/template-1.5-object-streams.pdf' => 'files/template-1.5-classic.pdf'],
            'note' => 'The PHP parser cannot read this file. The expected values come from the same document with a classic cross-reference table.'],
        'template-1.6-boxes' => ['note' => 'Page 1 has a crop box, pages 2 to 4 are rotated by 90, 180 and 270, page 5 has both.', 'calls' => array_merge(...array_map(fn ($n) => $page('template-1.6.pdf', $n), range(1, 5)))],
        'template-scaled' => ['calls' => [
            ['AddPage'], ['setSourceFile', 'files/template-1.4.pdf'], ['importPage', 1], ['getTemplateSize', 1], ['getTemplateSize', 1, 100], ['getTemplateSize', 1, 0, 100], ['useTemplate', 1, 10, 20, 100, 80],
            ['useTemplate', 1, 120, 20, 50], ['useTemplate', 1, 0, 200, 0, 60], ['useTemplate', 1],
        ]],
        'template-two-files' => ['calls' => [...$page('template-1.6.pdf', 1), ...$page('template-1.4.pdf', 1), ...$page('template-1.6.pdf', 2)]],
        'template-with-text-and-image' => ['calls' => [
            ...$page('template-1.4.pdf', 1), DEJAVU, ['SetFont', 'DejaVu', '', 14], ['SetTextColor', 0, 0, 0], ['SetXY', 30, 100], ['MultiCell', 80, 6, LOREM, 0, 'L'],
            ['Image', 'files/rgba.png', 100, 100, 30, 20, 'png'], ['Rect', 20, 200, 60, 3, 'F'],
        ]],
    ];

    return $all;
}

function document_cases(): array
{
    $content = [['SetFont', 'Helvetica', '', 12], ['AddPage'], ['Cell', 40, 10, 'secret (text)', 1, 1, 'L', false, 'https://example.org/secret'], DEJAVU, ['SetFont', 'DejaVu', '', 12], ['Cell', 40, 10, 'żółć'], ['Image', 'files/rgba.png', 20, 50, 30, 20]];
    $all = [
        'metadata' => ['calls' => [['SetTitle', 'A (title) \\ here'], ['SetAuthor', 'Zoë Ünal', true], ['SetSubject', 'Subject'], ['SetKeywords', 'one two'], ['SetCreator', 'Creator €', true], ['AddPage']]],
        'metadata-empty' => ['calls' => [['SetTitle', ''], ['SetAuthor', ''], ['SetSubject', ''], ['SetKeywords', ''], ['SetCreator', ''], ['AddPage']]],
        'metadata-raw-utf8' => ['note' => 'Without the UTF-8 flag the bytes go to the file as they are.', 'calls' => [['SetTitle', 'Zoë'], ['AddPage']]],
    ];
    $rights = ['none' => [], 'print' => ['print'], 'modify-print' => ['modify', 'print'], 'all' => ['print', 'modify', 'copy', 'annot-forms']];
    foreach ($rights as $name => $permissions) {
        $all["protection-$name"] = ['calls' => [...$content, ['SetTitle', 'Locked'], ['SetProtection', $permissions, '', 'owner-secret']]];
    }
    $all['protection-user-password'] = ['user_password' => 'open me', 'calls' => [...$content, ['SetProtection', ['modify', 'print'], 'open me', 'owner-secret']]];
    $all['protection-long-password'] = ['user_password' => str_repeat('0123456789', 4), 'note' => 'Only the first 32 bytes of a password count.', 'calls' => [['AddPage'], ['SetProtection', ['print'], str_repeat('0123456789', 4), str_repeat('abcdefghij', 4)]]];
    $all['protection-utf8-password'] = ['user_password' => 'pässwörd', 'note' => 'The password is used as UTF-8 bytes.', 'calls' => [['AddPage'], ['SetProtection', ['print'], 'pässwörd', 'owner-secret']]];
    $all['protection-template'] = ['calls' => [['setSourceFile', 'files/template-1.4.pdf'], ['importPage', 1], ['UseImportedPage'], ['SetProtection', ['print'], '', 'owner-secret']]];

    return $all;
}

function error_cases(): array
{
    return [
        'error-undefined-font' => ['error' => true, 'calls' => [['AddPage'], ['SetFont', 'Unknown', '', 12]]],
        'error-missing-style' => ['error' => true, 'calls' => [['AddPage'], DEJAVU, ['SetFont', 'DejaVu', 'B', 12]]],
        'error-page-number' => ['error' => true, 'calls' => [['setSourceFile', 'files/template-1.4.pdf'], ['importPage', 3]]],
        'error-page-zero' => ['error' => true, 'calls' => [['setSourceFile', 'files/template-1.4.pdf'], ['importPage', 0]]],
        'error-interlaced' => ['error' => true, 'calls' => [['AddPage'], ['Image', 'files/interlaced.png', 1, 1, 5, 5]]],
        'error-16-bit' => ['error' => true, 'calls' => [['AddPage'], ['Image', 'files/deep.png', 1, 1, 5, 5]]],
        'error-not-an-image' => ['error' => true, 'calls' => [['AddPage'], ['Image', 'files/not-an-image.png', 1, 1, 5, 5]]],
        'error-permission' => ['error' => true, 'calls' => [['AddPage'], ['SetProtection', ['fly'], '', 'x']]],
        'error-template-without-page' => ['error' => true, 'calls' => [['setSourceFile', 'files/template-1.4.pdf'], ['importPage', 1], ['useTemplate', 1, 0, 0, 10, 10]]],
    ];
}

/** Fixed random documents. They find rounding differences that a written case misses. */
function random_cases(): array
{
    $words = ['a', 'I', 'fox', 'jumps', 'Übergröße', 'булок', 'שלום', 'żółć', 'responsibility', '(x)', '\\', '0', '12.5%', '—', 'over'];
    $all = [];
    for ($seed = 1; $seed <= 40; $seed++) {
        mt_srand($seed);
        $number = fn ($low, $high) => mt_rand($low * 1000, $high * 1000) / 1000;
        $pick = fn (array $list) => $list[mt_rand(0, count($list) - 1)];
        $text = function ($most) use ($words, $pick, $seed) {
            $out = [];
            for ($i = mt_rand(1, $most); $i > 0; $i--) {
                $word = $pick($words);
                $out[] = $seed % 2 ? $word : preg_replace('/[^\x20-\x7e]/', 'e', $word);
            }

            return implode(mt_rand(0, 9) ? ' ' : "\n", $out);
        };
        $color = fn () => mt_rand(0, 3) ? [mt_rand(0, 255), mt_rand(0, 255), mt_rand(0, 255)] : [mt_rand(0, 255)];
        $font = fn () => $seed % 2 ? ['SetFont', 'DejaVu', '', mt_rand(8, 60) / 4] : ['SetFont', $pick(['Helvetica', 'Times', 'Courier']), $pick(['', 'B', 'I', 'BI']), mt_rand(16, 100) / 4];
        $border = fn () => $pick([0, 1, 'L', 'TB', 'LTRB', 'R']);
        $calls = [DEJAVU, ['AddPage', $pick(['P', 'L']), [$number(80, 300), $number(80, 300)]], $font()];
        for ($i = 0; $i < 30; $i++) {
            $calls[] = match (mt_rand(0, 12)) {
                0 => $font(),
                1 => ['SetTextColor', ...$color()],
                2 => ['SetFillColor', ...$color()],
                3 => ['SetDrawColor', ...$color()],
                4 => ['SetXY', $number(0, 70), $number(0, 70)],
                5 => ['Text', $number(0, 200), $number(0, 200), $text(4)],
                6, 7 => ['Cell', $number(5, 80), $number(1, 20), $text(4), $border(), mt_rand(0, 2), $pick(['L', 'C', 'R']), (bool) mt_rand(0, 1)],
                8, 9 => ['MultiCell', $number(15, 70), $number(3, 9), $text(40), $border(), $pick(['J', 'L', 'C', 'R']), (bool) mt_rand(0, 1)],
                10 => ['Write', $number(3, 9), $text(30)],
                11 => ['Rect', $number(0, 100), $number(0, 100), $number(0, 60), $number(0, 60), $pick(['', 'F', 'DF'])],
                12 => ['Image', 'files/rgb.png', $number(0, 100), $number(0, 100), $number(1, 60), $number(1, 60)],
            };
        }
        $all[sprintf('random-%02d', $seed)] = ['calls' => $calls];
    }

    return $all;
}
