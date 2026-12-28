<?php

// The cases of tFPDF 1.33 and FPDI 2.6. A name that starts with "error-" must fail.

const LOREM = 'The quick brown fox jumps over the lazy dog, then it rests (for a while) near the river\\bank. ';
const DEJAVU = ['AddFont', 'DejaVu', '', 'DejaVuSans.ttf', true];
const MONO = [['AddFont', 'Mono', 'I', 'DejaVuSansMono-Oblique.ttf', true], ['AddFont', 'Mono', 'IB', 'DejaVuSansMono-BoldOblique.ttf', true]];
const CORE = ['SetFont', 'Helvetica', '', 12];
const UNICODE = [DEJAVU, ['SetFont', 'DejaVu', '', 12]];

function cases(): array
{
    $all = [
        ...text_cases(), ...style_cases(), ...definition_cases(), ...hook_cases(), ...link_cases(), ...alias_cases(), ...page_cases(), ...image_cases(),
        ...document_cases(), ...template_cases(), ...import_cases(), ...error_cases(), ...random_cases(),
    ];
    ksort($all);

    return $all;
}

function bytes(string $bytes): array
{
    return ['bytes_hex' => bin2hex($bytes)];
}

function result_of(int $call): array
{
    return ['result_of' => $call];
}

function text_cases(): array
{
    $escapes = "a (b) \\ c\ttab\nline\rreturn";

    return [
        'text-zero' => ['calls' => [
            ['AddPage'], CORE, ['GetStringWidth', '0'], ['GetStringWidth', '00'], ['GetStringWidth', 0], ['Cell', 40, 8, '0', 1, 1, 'R'], ['Cell', 40, 8, 0, 1, 1, 'C'], ['Text', 10, 50, '0'], ['MultiCell', 40, 8, '0', 1, 'R'], ['Write', 8, '0'],
        ]],
        'text-escapes' => ['note' => 'Only the brackets, the backslash and the carriage return are escaped.', 'calls' => [
            ['AddPage'], CORE, ['Text', 10, 10, $escapes], ['Cell', 60, 8, $escapes, 0, 1], ...UNICODE, ['Text', 10, 50, $escapes], ['Cell', 60, 8, $escapes, 0, 1], ['Text', 10, 60, "\u{0128}\u{015C}\u{010D}\u{010A}\u{0109}"],
        ]],
        'text-missing-glyph' => ['calls' => [
            ['AddPage'], ...UNICODE, ['GetStringWidth', '中'], ['GetStringWidth', 'a中b'], ['GetStringWidth', "\u{1F600}"], ['GetStringWidth', "\u{20000}"], ['Text', 10, 10, 'a中b'], ['Cell', 40, 8, '中文', 1, 1, 'C'], ['Cell', 40, 8, "x\u{1F600}y", 1, 1, 'C'],
        ]],
        'text-zero-width' => ['note' => 'Fault: a character with an advance width of zero, such as a combining mark, measures 65.535 times the font size.', 'calls' => [
            ['AddPage'], ...UNICODE, ['GetStringWidth', "e\u{0301}"], ['GetStringWidth', "\u{200B}"], ['Text', 10, 10, "e\u{0301}a\u{200B}b"], ['Cell', 40, 8, "e\u{0301}", 1, 1, 'C'], ['MultiCell', 60, 8, "one e\u{0301} two three"],
        ]],
        'text-invalid-utf8' => ['note' => 'A Unicode font with bytes that are not UTF-8.', 'calls' => [['AddPage'], ...UNICODE, ['GetStringWidth', bytes("a\xe9b")], ['Text', 10, 10, bytes("a\xe9b")]]],
        'text-without-font' => ['note' => 'Only an empty cell works without a font.', 'calls' => [['AddPage'], ['Cell', 40, 8, '', 1, 1], ['Cell', 40, 8, null, 1, 1], ['GetPageWidth'], ['GetPageHeight']]],
        'ln' => ['calls' => [
            ['AddPage'], CORE, ['Ln'], ['GetY'], ['Cell', 20, 9, 'a'], ['Ln'], ['Ln', 0], ['Ln', -3], ['Ln', null], ['Image', 'files/rgb.png', null, null, 10], ['Ln'], ['MultiCell', 40, 5, "a\nb"], ['Ln'], ['Write', 7, 'w'], ['Ln'], ['Cell', 20, 0, 'zero'], ['Ln'],
        ]],
        'position' => ['calls' => [
            ['AddPage'], ['SetXY', 50, 60], ['SetY', 40], ['SetXY', 50, 60], ['SetY', 40, false], ['SetY', -40, false], ['SetX', -30], ['SetXY', -20, -30], ['SetX', 0], ['SetY', 0],
        ]],
        'write-mixed' => ['calls' => [
            ['AddPage'], CORE, ['Write', 6, LOREM], ['SetFont', '', 'B'], ['Write', 6, 'bold '], ['SetFont', '', 'U'], ['Write', 6, LOREM, 'https://example.org/'], ['SetFont', '', ''], ...UNICODE, ['Write', 8, ' '], ['Write', 8, LOREM.LOREM], ['Write', 8, "\n"], ['Write', 8, "a\n\nb"],
        ]],
        'colors' => ['calls' => [
            ['AddPage'], CORE, ['SetTextColor', 0], ['Text', 10, 10, 'a'], ['SetFillColor', 0], ['Text', 10, 20, 'b'], ['SetTextColor', 10, 10, 10], ['SetFillColor', 10], ['Text', 10, 30, 'c'], ['SetDrawColor', 0, 0, 1], ['SetTextColor', 5, 6], ['Text', 10, 40, 'd'], ['SetDrawColor', 300, -5, 12.5],
            ['AddPage'], ['Text', 10, 10, 'kept'],
        ]],
    ];
}

/** Fonts from the font definition files in tests/fixtures/files/definitions/. */
function definition_cases(): array
{
    $all = [];
    // A subset of a TrueType font (compressed), a Type1 font (not compressed) with its own encoding, and a font that is not embedded.
    foreach (['truetype' => 'CevicheOne-Regular.php', 'type1' => 'cmtt8.php', 'not-embedded' => 'not-embedded.php'] as $name => $file) {
        $all["definition-$name"] = ['calls' => [
            ['AddPage'], ['AddFont', 'Own', '', $file], ['SetFont', 'own', '', 14], ['GetStringWidth', 'Width 0123'], ['GetStringWidth', '0'], ['GetStringWidth', bytes("\xa3\xe9\xff\x01")],
            ['Cell', 60, 8, 'a (b) \\ c', 1, 1, 'C'], ['Text', 20, 60, bytes("caf\xe9 \x80\r")], ['SetFont', '', 'U', 14], ['Cell', 0, 8, 'underlined', 0, 1], ['SetFont', 'Own', '', 11], ['MultiCell', 50, 6, LOREM.LOREM], ['Write', 6, LOREM],
        ]];
    }
    $all['definition-mixed'] = ['calls' => [
        ['AddPage'], ['AddFont', 'Own', 'B', 'CevicheOne-Regular.php'], ['AddFont', 'Own', 'B', 'cmtt8.php'], ['AddFont', 'Other', '', 'cmtt8.php'], CORE, ['Write', 6, 'core '], ['SetFont', 'Own', 'BU', 20], ['Write', 6, 'underlined text '],
        ...UNICODE, ['Write', 6, 'żółć '], ['SetFont', 'Other', 'U', 9], ['Cell', 0, 6, 'monospaced', 1, 1, 'R'], ['Text', 10, 80, ''],
    ]];
    $all['error-definition-missing'] = ['calls' => [['AddPage'], ['AddFont', 'Own', '', 'missing.php']]];

    return $all;
}

function style_cases(): array
{
    $all = [];
    $calls = [['AddPage'], CORE];
    foreach (['', 'B', 'I', 'U', 'BI', 'IB', 'BU', 'UB', 'IU', 'BIU', 'UIB', 'biu', 'b'] as $style) {
        foreach (['Helvetica', 'Times', 'Courier', 'Symbol'] as $family) {
            $calls[] = ['SetFont', $family, $style, 11];
            $calls[] = ['Cell', 45, 6, "$family $style", 0, $family === 'Symbol' ? 1 : 0];
        }
    }
    $all['style-core'] = ['calls' => $calls];
    $all['style-unicode'] = ['calls' => [
        ['AddPage'], DEJAVU, ...MONO, ['SetFont', 'DejaVu', 'U', 12], ['Cell', 60, 8, 'żółć regular', 1, 1], ['SetFont', 'Mono', 'I', 12], ['Cell', 60, 8, 'żółć italic', 1, 1],
        ['SetFont', 'mono', 'BI'], ['Cell', 60, 8, 'żółć both', 1, 1], ['SetFont', 'MONO', 'ibu'], ['Cell', 60, 8, 'żółć both', 1, 1], ['Text', 10, 70, 'x'], ['GetStringWidth', 'both'],
    ]];
    $all['style-add-core-font'] = ['note' => 'AddFont for a standard font counts it before its first use.', 'calls' => [['AddFont', 'Times', 'b'], ['AddFont', 'times', 'B'], CORE, ['AddPage'], ['SetFont', 'Times', 'B'], ['Cell', 20, 8, 'x']]];
    $all['font-size-zero'] = ['note' => 'Size 0 keeps the size, which starts at 12.', 'calls' => [
        ['AddPage'], ['SetFont', 'Helvetica'], ['Text', 10, 10, 'a'], ['SetFont', 'Times', 'B', 0], ['Text', 10, 20, 'b'], ['SetFont', '', 'I', 9.5], ['SetFont', '', '', 0], ['Text', 10, 30, 'c'], ['SetFont', 'Arial'], ['SetFont', 'Arial'], ['SetFont', 'Helvetica'], ['GetStringWidth', 'abc'],
    ]];
    $all['font-size-set'] = ['calls' => [
        CORE, ['SetFontSize', 20], ['AddPage'], ['SetFontSize', 20], ['SetFontSize', 7.25], ['Text', 10, 10, 'a'], ['SetFont', 'Helvetica', 'U'], ['Text', 10, 20, 'b'], ['SetFontSize', 30], ['Text', 10, 40, 'c'], ['AddPage'], ['Text', 10, 40, 'd'],
    ]];
    foreach (['core' => [['SetFont', 'Helvetica', 'U', 12]], 'unicode' => [DEJAVU, ['SetFont', 'DejaVu', 'U', 12]]] as $kind => $font) {
        $all["underline-$kind"] = ['calls' => [
            ['AddPage'], ...$font, ['SetTextColor', 200, 0, 0], ['Text', 20, 20, 'Text call'], ['Text', 20, 25, ''], ['Text', 20, 30, ' '], ['SetXY', 20, 40], ['Cell', 60, 8, 'left', 1, 2, 'L', false, 'https://example.org/'], ['Cell', 60, 8, 'centre', 1, 2, 'C'], ['Cell', 60, 8, 'right', 1, 2, 'R'], ['Cell', 60, 8, '', 1, 2],
            ['MultiCell', 60, 6, LOREM.LOREM, 1, 'J'], ['MultiCell', 60, 6, LOREM, 0, 'R'], ['Write', 6, LOREM.LOREM], ['SetTextColor', 0], ['Write', 6, 'black'], ['SetFont', '', ''], ['Write', 6, 'off'],
        ]];
    }

    return $all;
}

function hook_cases(): array
{
    $header = [['SetFont', 'Times', 'BI', 9], ['SetTextColor', 0, 0, 200], ['SetDrawColor', 200, 0, 0], ['SetFillColor', 240, 240, 200], ['SetLineWidth', 1], ['SetXY', 20, 5], ['Cell', 80, 7, 'Header {page}', 1, 1, 'C', true], ['Ln', 4]];
    $footer = [['SetY', -15], ['SetFont', 'Helvetica', 'I', 8], ['SetLineWidth', 0.5], ['Cell', 0, 10, 'Page {page}/{nb}', 'T', 0, 'C']];

    return [
        'header' => ['header' => $header, 'note' => 'The position after the header is where the page starts. Font, colors and line width come back.', 'calls' => [
            ['AddPage'], CORE, ['SetTextColor', 9], ['SetDrawColor', 9], ['SetLineWidth', 0.4], ['Cell', 40, 8, 'one', 1, 1], ['AddPage'], ['Cell', 40, 8, 'two', 1, 1], ['SetFillColor', 1, 2, 3], ['AddPage', 'L'], ['Cell', 40, 8, 'three', 1, 1, '', true],
        ]],
        'header-no-changes' => ['header' => [['Rect', 5, 5, 20, 3]], 'calls' => [CORE, ['SetLineWidth', 0.4], ['AddPage'], ['Cell', 40, 8, 'one'], ['AddPage'], ['Cell', 40, 8, 'two']]],
        'header-page-break' => ['header' => $header, 'footer' => $footer, 'note' => 'Automatic breaks: x stays, y is where the header ends.', 'calls' => [
            ['AliasNbPages'], ['AddPage'], ...UNICODE, ['SetXY', 40, 240], ['MultiCell', 70, 6, str_repeat(LOREM, 6), 1, 'J'], ['SetXY', 60, 270], ['Image', 'files/rgb.png', null, null, 30, 20], ['SetY', 270], ['Write', 6, str_repeat(LOREM, 3)],
        ]],
        'header-core-justified-break' => ['header' => $header, 'calls' => [['AddPage'], CORE, ['SetXY', 40, 250], ['MultiCell', 70, 6, str_repeat(LOREM, 6), 0, 'J']]],
        'header-below-limit' => ['header' => [CORE, ['SetY', 285], ['Cell', 40, 20, 'no break here', 1, 1], ['Image', 'files/rgb.png', null, null, 30, 20], ['SetY', 30]], 'footer' => [['SetY', -5], ['Image', 'files/rgb.png', null, null, 30, 20], ['Cell', 40, 20, 'nor here']], 'calls' => [['AddPage'], ['Text', 10, 50, 'font of the header'], ['AddPage']]],
        'header-margins' => ['header' => [['SetLeftMargin', 30], ['SetTopMargin', 40], ['SetFont', 'Times', '', 10], ['Text', 10, 10, 'h']], 'note' => 'Margins that a header changes stay. The top margin counts from the next page.', 'calls' => [['AddPage'], CORE, ['Cell', 20, 8, 'a', 1, 1], ['AddPage'], ['Cell', 20, 8, 'b', 1, 1]]],
        'header-only-font' => ['header' => [['SetFont', 'Times', '', 10], ['Cell', 20, 8, 'h', 0, 1]], 'note' => 'Without an active font, the font of the header stays active.', 'calls' => [['AddPage'], ['Cell', 20, 8, 'body'], ['AddPage'], ['Cell', 20, 8, 'body']]],
        'cell-higher-than-page' => ['calls' => [['AddPage'], CORE, ['Cell', 40, 400, 'high', 1, 1], ['PageNo'], ['Cell', 40, 8, 'next', 1, 1], ['PageNo']]],
        'page-break-keeps-format' => ['note' => 'An automatic page keeps orientation, size and rotation. AddPage without arguments goes back to the document.', 'calls' => [
            ['AddPage', 'L', 'A5', 90], CORE, ['MultiCell', 60, 9, str_repeat(LOREM, 5)], ['PageNo'], ['AddPage'], ['GetPageWidth'], ['Cell', 20, 5, 'x'],
        ]],
        'page-break-columns' => ['page_break' => ['columns' => [10, 110], 'top' => 40], 'header' => $header, 'calls' => [['AddPage'], ...UNICODE, ['SetXY', 10, 220], ['MultiCell', 80, 7, str_repeat(LOREM, 30), 0, 'J']]],
    ];
}

function link_cases(): array
{
    return [
        'link-internal' => ['note' => 'Links to an earlier, the same and a later page. The number of the link is what AddLink returns.', 'calls' => [
            CORE, ['AddLink'], ['AddLink'], ['AddLink'], ['AddPage'], ['SetLink', 1], ['Cell', 50, 8, 'to page 2', 1, 1, 'C', false, 2], ['Write', 6, str_repeat('to page 3 in many words ', 7), 3], ['Image', 'files/rgb.png', 10, 100, 30, 0, '', 2],
            ['Link', 50, 100, 20, 10, 3], ['Link', 80, 100, 20, 10, 'https://example.org/area'], ['AddPage'], ['SetY', 80], ['SetLink', 2, -1], ['Cell', 50, 8, 'to page 1', 0, 1, 'L', false, 1], ['AddPage'], ['SetLink', 3, 25.5, 3], ['Cell', 50, 8, 'to the same page', 0, 1, 'R', false, 3],
        ]],
        'link-page-sizes' => ['document' => ['L', 'mm', 'A5'], 'note' => 'The destination uses the height of the target page.', 'calls' => [
            CORE, ['AddLink'], ['AddLink'], ['AddPage'], ['Link', 1, 2, 3, 4, 1], ['Link', 5, 6, 7, 8, 2], ['AddPage', 'P', [100, 300]], ['SetLink', 1, 20], ['SetLink', 2, 20, 1], ['Link', 1, 2, 3, 4, 1], ['Link', 5, 6, 7, 8, 2],
        ]],
        'link-set-twice' => ['note' => 'The last SetLink wins, also for areas that exist already.', 'calls' => [['AddLink'], ['AddPage'], ['Link', 1, 1, 9, 9, 1], ['SetLink', 1, 10], ['AddPage'], ['SetLink', 1, 20], ['SetLink', 1, 30, 2]]],
        'link-without-target' => ['note' => 'A link without SetLink, and one to a page that does not exist, point to no page. A port may refuse them.', 'calls' => [['AddLink'], ['AddLink'], ['AddPage'], ['Link', 1, 1, 9, 9, 1], ['SetLink', 2, 10, 7], ['Link', 20, 1, 9, 9, 2]]],
        'link-address-characters' => ['note' => 'An address with characters above ASCII becomes UTF-16.', 'calls' => [['AddPage'], ['Link', 1, 1, 9, 9, 'https://example.org/a(b)\\c'], ['Link', 1, 1, 9, 9, 'https://example.org/żółć'], ['Link', 50, 50, -10, -5, 'https://example.org/negative']]],
        'link-in-hooks' => ['header' => [['Link', 1, 1, 5, 5, 1]], 'footer' => [['Link', 1, 290, 5, 5, 'https://example.org/footer']], 'calls' => [['AddLink'], ['AddPage'], ['SetLink', 1], ['AddPage']]],
        'link-justified' => ['note' => 'The area of a cell uses the plain width of the text.', 'calls' => [['AddPage'], ...UNICODE, ['Cell', 60, 0, 'no height', 0, 1, 'L', false, 'https://example.org/'], ['Cell', 10, 8, 'wider than its cell', 0, 1, 'R', false, 'https://example.org/'], ['Cell', 60, 8, ' ', 0, 1, 'L', false, 'https://example.org/']]],
    ];
}

function alias_cases(): array
{
    $pages = fn (string $alias, array ...$first) => [...$first, ['AddPage'], ['Cell', 60, 8, "Page 1 of $alias", 1, 1, 'R'], ['MultiCell', 60, 6, "$alias pages in $alias", 0, 'C'], ['Text', 100, 100, $alias], ...array_fill(0, 11, ['AddPage'])];

    return [
        'alias-core' => ['note' => 'The place is measured with the alias, not with the number.', 'calls' => $pages('{nb}', ['AliasNbPages'], CORE)],
        'alias-unicode' => ['calls' => $pages('{nb}', ['AliasNbPages'], ...UNICODE)],
        'alias-own-name' => ['calls' => $pages('TOTAL', ['AliasNbPages', 'TOTAL'], ...UNICODE)],
        'alias-after-font' => ['note' => 'The alias is set after the font. The digits 1 and 2 are not in the embedded font, unless the text uses them.', 'calls' => [...UNICODE, ['AliasNbPages'], ['AddPage'], ['Text', 10, 10, '{nb}'], ...array_fill(0, 11, ['AddPage'])]],
        'alias-escaped' => ['note' => 'An alias with a character that needs an escape is never found.', 'calls' => $pages('(nb)', ['AliasNbPages', '(nb)'], CORE)],
        'alias-off' => ['calls' => $pages('{nb}', CORE)],
        'alias-both-fonts' => ['calls' => [['AliasNbPages'], ['AddPage'], CORE, ['Text', 10, 10, 'x{nb}y'], ...UNICODE, ['Text', 10, 20, 'x{nb}y'], ['Write', 8, '{nb}'], ['AddPage']]],
        'alias-justified' => ['calls' => [['AliasNbPages'], ['AddPage'], ...UNICODE, ['MultiCell', 50, 6, str_repeat('of {nb} pages ', 12)], ['AddPage']]],
        'alias-link-and-title' => ['note' => 'Only the page content is replaced.', 'calls' => [['AliasNbPages'], ['SetTitle', '{nb}'], ['AddPage'], ['Link', 1, 1, 5, 5, 'https://example.org/{nb}']]],
        'alias-empty' => ['calls' => $pages('{nb}', ['AliasNbPages', ''], CORE)],
    ];
}

function page_cases(): array
{
    $all = [];
    $mark = [CORE, ['Cell', 0, 1, 'mark', 1, 1, 'R'], ['Line', 1, 1, 2.345, 3.456], ['GetPageWidth'], ['GetPageHeight']];
    foreach (['A3', 'a4', 'A5', 'Letter', 'LEGAL'] as $size) {
        foreach (['P', 'L'] as $side) {
            $all['size-'.strtolower("$size-$side")] = ['document' => [$side, 'mm', $size], 'calls' => [['AddPage'], ...$mark, ['AddPage', $side === 'P' ? 'L' : 'P'], ...$mark, ['AddPage', '', 'A4'], ...$mark]];
        }
    }
    foreach (['pt' => [300, 400], 'mm' => [100, 150], 'cm' => [10, 15.5], 'in' => [8.5, 11]] as $unit => $size) {
        $calls = [['AddPage'], ['GetX'], ['GetY'], ['GetPageWidth'], ['SetFont', 'Helvetica', 'U', 10], ['Cell', 0, $size[1] / 20, 'unit', 1, 1, 'C'], ['GetStringWidth', 'unit'], ['SetLineWidth', $size[0] / 300], ['Rect', $size[0] / 10, $size[1] / 2, $size[0] / 5, $size[1] / 7, 'DF'],
            DEJAVU, ['SetFont', 'DejaVu', '', 9], ['MultiCell', $size[0] / 2, $size[1] / 40, LOREM.LOREM], ['Image', 'files/rgb.png', $size[0] / 2, $size[1] / 2], ['Write', $size[1] / 30, LOREM, 'https://example.org/'], ['Ln'], ['AddPage', 'L', 'A5'], ['Cell', 0, $size[1] / 20, 'unit', 1, 1]];
        $all["unit-$unit"] = ['document' => ['P', $unit, $size], 'calls' => $calls];
        $all["unit-$unit-a4"] = ['document' => ['Portrait', $unit], 'calls' => $calls];
    }

    return $all + [
        'orientation-names' => ['document' => ['landscape', 'mm', [100, 200]], 'note' => 'AddPage reads only the first letter.', 'calls' => [['AddPage'], ['GetPageWidth'], ['AddPage', 'portrait'], ['GetPageWidth'], ['AddPage', 'Landscape'], ['GetPageWidth'], ['AddPage', 'p'], ['GetPageWidth']]],
        'orientation-unknown' => ['note' => 'AddPage takes every letter other than P as landscape. A port may refuse it.', 'calls' => [['AddPage', 'X'], ['GetPageWidth'], ['AddPage'], ['GetPageWidth']]],
        'rotation' => ['calls' => array_merge(...array_map(fn ($angle) => [['AddPage', '', '', $angle], ['Text', 10, 10, "$angle"]], [0, 90, 180, 270, 360, -90, 450]))] + ['header' => [CORE]],
        'rotation-and-size' => ['calls' => [['AddPage', 'L', [100, 200], 270], ['GetPageWidth'], ['AddPage', 'P', 'A3', 90], ['GetPageWidth'], ['AddPage'], ['GetPageWidth']]],
        'margins' => ['calls' => [
            ['SetMargins', 20, 30], ['AddPage'], CORE, ['Cell', 0, 8, 'right is left', 1, 1], ['SetMargins', 40, 50, 60], ['GetX'], ['Cell', 0, 8, 'x did not move', 1, 1], ['Cell', 0, 8, 'new margins', 1, 1], ['AddPage'], ['Cell', 0, 8, 'top', 1, 1],
            ['SetMargins', 0, 0], ['AddPage'], ['Cell', 0, 8, 'none', 1, 1], ['SetLeftMargin', 15], ['SetRightMargin', 25], ['SetTopMargin', 35], ['Write', 8, LOREM.LOREM],
        ]],
        'automatic-break-setting' => ['calls' => [
            ['AddPage'], CORE, ['SetAutoPageBreak', false], ['AcceptPageBreak'], ['SetY', 290], ['Cell', 20, 20, 'a', 1, 1], ['PageNo'], ['SetAutoPageBreak', true], ['AcceptPageBreak'], ['SetY', 290], ['Cell', 20, 7, 'b', 1, 1], ['PageNo'], ['Cell', 20, 7, 'c', 1, 1], ['PageNo'], ['SetAutoPageBreak', true, 100], ['AddPage', 'L'], ['SetY', 100], ['Cell', 20, 11, 'd', 1, 1], ['PageNo'],
        ]],
        'drawing' => ['calls' => [
            ['SetLineWidth', 0.3], ['AddPage'], ['Rect', 10, 10, 20, 20], ['Rect', 10, 10, 20, 20, 'D'], ['Rect', 10, 10, 20, 20, 'F'], ['Rect', 10, 10, 20, 20, 'FD'], ['Rect', 10, 10, 20, 20, 'DF'], ['Rect', 10, 10, 20, 20, 'f'], ['Line', -1, -1, 300, 300], ['SetLineWidth', 0], ['Line', 5, 5, 6, 6],
        ]],
    ];
}

function image_cases(): array
{
    $all = [];
    foreach (['gray.jpg', 'cmyk.jpg', 'gray-1-bit.png', 'gray-4-bit.png', 'palette-2-bit.png', 'palette-1-bit-transparent.png', 'palette-half-transparent.png', 'plain.gif', 'colors-20.gif', 'transparent.gif', 'interlaced.gif', 'animated.gif', 'offset-frame.gif'] as $file) {
        $all['image-'.strtr($file, '.', '-')] = ['calls' => [['AddPage'], ['Image', "files/$file", 20, 30, 40]]];
    }
    foreach (['error-image-interlaced' => 'adam7.png', 'error-image-16-bit' => 'gray-16-bit.png', 'error-image-16-bit-alpha' => 'rgba-16-bit.png', 'error-image-no-palette' => 'palette-missing.png', 'error-image-truncated' => 'truncated.png', 'error-image-gif' => 'not-a-gif.gif', 'error-image-wrong-name' => 'png-named.jpg'] as $name => $file) {
        $all[$name] = ['calls' => [['AddPage'], ['Image', "files/$file", 20, 30, 40]]];
    }

    return $all + [
        'image-sizes' => ['note' => 'Negative values are a resolution. One of them alone keeps the ratio.', 'calls' => [
            ['AddPage'], ['Image', 'files/rgb.png', 10, 10], ['Image', 'files/rgb.png', 10, 10, -72], ['Image', 'files/rgb.png', 10, 10, 0, -72], ['Image', 'files/rgb.png', 10, 10, -300, -150], ['Image', 'files/rgb.png', 10, 10, 20, -72], ['Image', 'files/rgb.png', 10, 10, -72, 20], ['Image', 'files/rgb.png', 10, 10, 20], ['Image', 'files/rgb.png', 10, 10, 0, 20],
        ]],
        'image-flow' => ['calls' => [
            ['AddPage'], ['Image', 'files/rgb.png'], ['Image', 'files/rgb.png', 50], ['Image', 'files/rgb.png', null, 80], ['GetY'], ['SetXY', 40, 270], ['Image', 'files/rgb.png', null, null, 0, 20], ['PageNo'], ['SetAutoPageBreak', false], ['SetY', 290], ['Image', 'files/rgb.png', null, null, 0, 20], ['PageNo'], ['Image', 'files/rgb.png', 10, 290, 0, 20], ['Image', 'files/rgb.png', -10, -10, 5],
        ]],
        'image-flow-break-refused' => ['page_break' => ['columns' => [10, 110], 'top' => 40], 'calls' => [['AddPage'], ['SetY', 260], ['Image', 'files/rgb.png', null, null, 0, 40], ['GetX'], ['GetY'], ['SetY', 260], ['Image', 'files/rgb.png', null, null, 0, 40], ['GetX'], ['GetY'], ['PageNo']]],
        'image-types' => ['note' => 'The type is the extension or the argument, in any case.', 'calls' => [['AddPage'], ['Image', 'files/rgb.jpg', 10, 10, 20, 0, 'JPEG'], ['Image', 'files/rgb.png', 10, 40, 20, 0, 'PNG'], ['Image', 'files/plain.gif', 10, 70, 20, 0, 'Gif'], ['Image', 'files/png-named.jpg', 10, 90, 20, 0, 'png']]],
        'image-links' => ['calls' => [['AddLink'], ['AddPage'], ['SetLink', 1], ['Image', 'files/rgb.png', 10, 10, 20, 15, '', 'https://example.org/image'], ['Image', 'files/rgb.png', null, null, 20, 15, '', 1]]],
        'image-alpha-page-group' => ['note' => 'One image with alpha gives every page a transparency group and PDF 1.4.', 'calls' => [['AddPage'], ['AddPage'], ['Image', 'files/gray-alpha.png', 10, 10]]],
    ];
}

function document_cases(): array
{
    $all = [];
    foreach (['fullpage', 'fullwidth', 'real', 'default', 75, 66.5, 0] as $zoom) {
        $all['zoom-'.strtr((string) $zoom, '.', '-')] = ['calls' => [['SetDisplayMode', $zoom], ['AddPage'], ['AddPage']]];
    }
    foreach (['single', 'continuous', 'two', 'default'] as $layout) {
        $all["layout-$layout"] = ['calls' => [['SetDisplayMode', 'fullpage', $layout], ['AddPage']]];
    }
    $fields = ['SetTitle', 'SetAuthor', 'SetSubject', 'SetKeywords', 'SetCreator'];

    return $all + [
        'display-mode-twice' => ['calls' => [['SetDisplayMode', 'real', 'two'], ['SetDisplayMode', 'fullwidth'], ['AddPage']]],
        'compression-on' => ['note' => 'The recorder switches compression off, and this case switches it on again.', 'calls' => [['SetCompression', true], ['AddPage'], CORE, ['Text', 10, 10, 'x'], ['Image', 'files/palette.png', 10, 10, 10], ['setSourceFile', 'files/source-filters.pdf'], ['importPage', 4], ['useTemplate', result_of(6)], ['beginTemplate', 50, 50], ['Text', 1, 5, 'own'], ['endTemplate'], ['useTemplate', result_of(8)]]],
        'metadata-ascii' => ['calls' => [...array_map(fn ($call) => [$call, "$call (text) \\"], $fields), ['AddPage']]],
        'metadata-latin-1' => ['note' => 'Without the flag the bytes are ISO 8859-1.', 'calls' => [...array_map(fn ($call) => [$call, bytes("caf\xe9 $call")], $fields), ['AddPage']]],
        'metadata-utf-8' => ['calls' => [...array_map(fn ($call) => [$call, "żółć $call", true], $fields), ['AddPage']]],
        'metadata-utf-8-without-flag' => ['calls' => [['SetTitle', 'żółć'], ['AddPage']]],
        'metadata-empty' => ['note' => 'Empty values stay in the file.', 'calls' => [['SetTitle', ''], ['SetAuthor', 'first'], ['SetAuthor', ''], ['AddPage']]],
        'metadata-order' => ['calls' => [['SetCreator', 'c'], ['SetTitle', 't'], ['AddPage'], ['SetAuthor', 'a']]],
        'output-twice' => ['calls' => [['AddPage'], ['Output', 'S'], ['Output', 'S'], ['Close']]],
        'output-parameter-order' => ['calls' => [['AddPage'], ['Output', 'name.pdf', 'S'], ['Output', 's', 'name.pdf']]],
        'close-without-page' => ['footer' => [['Line', 1, 1, 2, 2]], 'header' => [['Line', 3, 3, 4, 4]], 'calls' => [['PageNo'], ['Close'], ['PageNo'], ['Close']]],
    ];
}

function template_cases(): array
{
    return [
        'own-template' => ['note' => 'A template that the program draws. The state of the page comes back after it.', 'calls' => [
            ['AddPage'], CORE, ['SetTextColor', 200, 0, 0], ['SetDrawColor', 0, 0, 200], ['SetFillColor', 230], ['SetLineWidth', 0.5], ['SetXY', 40, 50], ['beginTemplate', 80, 40], ['GetPageWidth'], ['Cell', 0, 8, 'inside', 1, 1, 'C', true], ['SetFont', 'Times', 'BU', 9], ['SetTextColor', 0], ['SetXY', 5, 20], ['MultiCell', 60, 5, LOREM], ['SetLineWidth', 2], ['Line', 0, 0, 80, 40], ['endTemplate'],
            ['Cell', 40, 8, 'outside', 1, 1], ['useTemplate', 0, 10, 100], ['useTemplate', 0, 100, 100, 40], ['useTemplate', 0, 100, 150, null, 60], ['useTemplate', 0, 10, 200, 30, 30], ['getTemplateSize', 0], ['getTemplateSize', 0, 40], ['getTemplateSize', 0, null, 10], ['getTemplateSize', 5], ['AddPage'],
        ]],
        'own-template-page-size' => ['note' => 'Without a size the template is as large as the page. It keeps the margins.', 'calls' => [['AddPage', 'L', 'A5'], ['SetMargins', 15, 25, 35], CORE, ['beginTemplate'], ['Cell', 0, 8, 'x', 1, 1], ['endTemplate'], ['AddPage'], ['useTemplate', 0]]],
        'own-template-no-break' => ['note' => 'No automatic page break inside a template.', 'calls' => [['AddPage'], CORE, ['beginTemplate', 100, 30], ['MultiCell', 80, 8, LOREM.LOREM], ['endTemplate'], ['AcceptPageBreak'], ['useTemplate', 0]]],
        'own-template-before-page' => ['calls' => [CORE, ['beginTemplate', 100, 30], ['SetDrawColor', 1, 2, 3], ['SetFillColor', 4, 5, 6], ['SetLineWidth', 1], ['SetFont', 'Times', '', 14], ['SetFontSize', 15], ['Cell', 50, 8, 'x', 1, 0, '', true], ['endTemplate'], ['AddPage'], ['Cell', 50, 8, 'x', 1, 0, '', true], ['useTemplate', 0]]],
        'own-template-nested' => ['calls' => [['AddPage'], CORE, ['beginTemplate', 40, 20], ['Text', 5, 10, 'inner'], ['endTemplate'], ['beginTemplate', 100, 100], ['useTemplate', 0, 10, 10], ['Image', 'files/rgb.png', 5, 5, 10], ['endTemplate'], ['useTemplate', 1]]],
        'own-template-group' => ['calls' => [['AddPage'], ['beginTemplate', 40, 20, true], ['Rect', 1, 1, 5, 5], ['endTemplate'], ['useTemplate', 0]]],
        'own-template-unused' => ['calls' => [['AddPage'], ['endTemplate'], ['beginTemplate', 40, 20], ['Rect', 1, 1, 5, 5], ['endTemplate']]],
        'own-template-alias' => ['note' => 'The alias for the number of pages stays as it is inside a template.', 'calls' => [['AliasNbPages'], ['AddPage'], CORE, ['beginTemplate', 40, 20], ['Text', 1, 5, '{nb}'], ['endTemplate'], ['useTemplate', 0], ['Text', 1, 5, '{nb}']]],
        'own-template-imported-page' => ['calls' => [['AddPage'], ['setSourceFile', 'files/source-boxes.pdf'], ['importPage', 1], ['beginTemplate', 100, 100], ['useTemplate', result_of(2), 5, 5, 50], ['endTemplate'], ['useTemplate', 1], ['useTemplate', 1, 100, 100, 50]]],
        'own-template-unicode-font' => ['calls' => [['AddPage'], ...UNICODE, ['beginTemplate', 80, 20], ['Cell', 60, 8, 'wnętrze'], ['endTemplate'], ['useTemplate', 0], ['Text', 10, 50, 'żółć']]],
        'own-template-font-change' => ['note' => 'Fault: a template that selects another font breaks the font list. The second font of the document is lost.', 'calls' => [['AddPage'], CORE, ['beginTemplate', 80, 20], ['SetFont', 'Times', '', 9], ['Cell', 60, 8, 'times'], ['endTemplate'], ['Cell', 60, 8, 'helvetica'], ['SetFont', 'Times', '', 9], ['Cell', 60, 8, 'times']]],
        'own-template-font-kind' => ['note' => 'Fault: after a template that changes from a Unicode font to a standard font, the text of the page is no longer UTF-16.', 'calls' => [['AddPage'], ...UNICODE, ['beginTemplate', 80, 20], CORE, ['Cell', 60, 8, 'core'], ['endTemplate'], ['Text', 10, 50, 'plain']]],
        'own-template-adjust-page' => ['calls' => [['AddPage'], ['beginTemplate', 120, 60], ['Rect', 1, 1, 5, 5], ['endTemplate'], ['useTemplate', 0, 0, 0, 60, null, true], ['GetPageWidth'], ['GetPageHeight'], ['Rect', 1, 1, 5, 5]]],
        'page-format' => ['note' => 'setPageFormat changes the size of the open page.', 'calls' => [['AddPage'], CORE, ['Text', 10, 10, 'before'], ['setPageFormat', 'A5', 'L'], ['GetPageWidth'], ['Text', 10, 10, 'after'], ['SetY', 130], ['Cell', 20, 8, 'break'], ['PageNo'], ['GetPageWidth'], ['setPageFormat', [50, 60], 'P'], ['GetPageWidth'], ['AddPage'], ['GetPageWidth']]],
    ];
}

function import_cases(): array
{
    $all = [];
    $boxes = [['setSourceFile', 'files/source-boxes.pdf']];
    foreach (['MediaBox', 'CropBox', 'BleedBox', 'TrimBox', 'ArtBox'] as $box) {
        $calls = $boxes;
        foreach ([1, 2, 3, 4, 5, 6] as $page) {
            array_push($calls, ['importPage', $page, $box], ['getImportedPageSize', result_of(count($calls))], ['UseImportedPage']);
        }
        $all['import-'.strtolower($box)] = ['calls' => $calls];
    }
    $calls = $boxes;
    foreach (range(7, 14) as $page) {
        array_push($calls, ['importPage', $page], ['getTemplateSize', result_of(count($calls))], ['UseImportedPage']);
    }
    $all['import-page-variants'] = ['note' => 'Rotation above 360, reversed and negative boxes, a crop box larger than the page, no content, an empty list of contents, and a user unit that is ignored.', 'calls' => $calls];
    $calls = [['setSourceFile', 'files/source-filters.pdf']];
    foreach (range(1, 8) as $page) {
        array_push($calls, ['importPage', $page], ['UseImportedPage']);
    }
    $all['import-filters'] = ['note' => 'One stream is copied as it is, with its filter. Several streams are decoded and joined. A stream that cannot be decoded is left out.', 'calls' => $calls];
    $calls = [['setSourceFile', 'files/source-page-tree.pdf']];
    foreach (range(1, 3) as $page) {
        array_push($calls, ['importPage', $page], ['UseImportedPage']);
    }
    $all['import-page-tree'] = ['calls' => $calls];
    $calls = [['setSourceFile', 'files/source-links.pdf']];
    foreach (range(1, 5) as $page) {
        array_push($calls, ['importPage', $page, 'CropBox', true, true], ['UseImportedPage']);
    }

    return $all + [
        'import-links' => ['note' => 'With the fourth argument, links to web addresses are copied. Other annotations are not.', 'calls' => $calls],
        'import-links-scaled' => ['calls' => [['AddPage'], ['setSourceFile', 'files/source-links.pdf'], ['importPage', 1, 'CropBox', true, true], ['useTemplate', result_of(2), 20, 30, 50, 100], ['useImportedPage', result_of(2), 100, 30, 50]]],
        'import-links-off' => ['calls' => [['setSourceFile', 'files/source-links.pdf'], ['importPage', 1], ['UseImportedPage']]],
        'import-same-page' => ['note' => 'The same page with the same options gives the same id. Other options give another one.', 'calls' => [
            ['AddPage'], ['setSourceFile', 'files/source-boxes.pdf'], ['importPage', 1], ['importPage', 1], ['importPage', 1, '/CropBox'], ['importPage', 1, 'MediaBox'], ['importPage', 1, 'CropBox', false], ['importPage', 1, 'CropBox', true, true], ['importPage', '1'],
            ['setSourceFile', 'files/source-version.pdf'], ['importPage', 1], ['setSourceFile', 'files/source-boxes.pdf'], ['importPage', 1],
        ]],
        'import-no-group' => ['note' => 'Without a transparency group the version stays that of the source file.', 'calls' => [['AddPage'], ['setSourceFile', 'files/source-page-tree.pdf'], ['importPage', 1, 'CropBox', false], ['useTemplate', result_of(2)]]],
        'import-version' => ['note' => 'The version in the catalog wins over the file header. Opening the file is enough.', 'calls' => [['AddPage'], ['setSourceFile', 'files/source-version.pdf']]],
        'import-sizes' => ['calls' => [
            ['AddPage'], ['setSourceFile', 'files/source-boxes.pdf'], ['importPage', 2], ['getImportedPageSize', result_of(2)], ['getImportedPageSize', result_of(2), 100], ['getImportedPageSize', result_of(2), null, 100], ['getImportedPageSize', result_of(2), 30, 100], ['getImportedPageSize', 'unknown'], ['getTemplateSize', 'unknown'],
            ['useImportedPage', result_of(2)], ['useImportedPage', result_of(2), 10, 20, 100], ['useImportedPage', result_of(2), 10, 20, null, 50], ['useImportedPage', result_of(2), -5, -6, 70, 80], ['useImportedPage', result_of(2), ['x' => 7, 'y' => 8, 'width' => 90]],
        ]],
        'import-adjust-page' => ['note' => 'The page takes the size and the orientation of the template.', 'calls' => [
            ['AddPage'], ['setSourceFile', 'files/source-boxes.pdf'], ['importPage', 2], ['useTemplate', result_of(2), 0, 0, null, null, true], ['GetPageWidth'], ['GetPageHeight'], ['AddPage'], ['GetPageWidth'], ['useTemplate', result_of(2), 10, 10, 100, null, true], ['GetPageWidth'], CORE, ['Text', 5, 5, 'on top'],
        ]],
        'import-unit-points' => ['document' => ['P', 'pt'], 'calls' => [['AddPage'], ['setSourceFile', 'files/source-boxes.pdf'], ['importPage', 1], ['useTemplate', result_of(2), 10, 20, 100]]],
    ];
}

function error_cases(): array
{
    $source = ['setSourceFile', 'files/source-boxes.pdf'];
    $cases = [
        'unit' => [['P', 'km']], 'orientation' => [['X']], 'size' => [['P', 'mm', 'B5']],
        'page-size' => [['AddPage', '', 'B5']], 'rotation' => [['AddPage', '', '', 45]], 'zoom' => [['SetDisplayMode', 'huge']], 'zoom-number-as-text' => [['SetDisplayMode', '50']], 'layout' => [['SetDisplayMode', 'real', 'three']],
        'called' => [['Error', 'my text']], 'no-page-text' => [CORE, ['Text', 1, 1, 'x']], 'no-page-line' => [['Line', 1, 1, 2, 2]], 'no-page-cell' => [CORE, ['Cell', 10, 10, 'x']], 'no-page-image' => [['Image', 'files/rgb.png', 1, 1]],
        'no-font-text' => [['AddPage'], ['Text', 1, 1, 'x']], 'no-font-cell' => [['AddPage'], ['Cell', 10, 10, 'x']], 'no-font-multicell' => [['AddPage'], ['MultiCell', 10, 10, '']], 'no-font-write' => [['AddPage'], ['Write', 10, '']],
        'font-family' => [['SetFont', 'Unknown', 'BU', 12]], 'font-style' => [DEJAVU, ['SetFont', 'DejaVu', 'B', 12]],
        'closed-page' => [['AddPage'], ['Close'], ['AddPage']], 'closed-line' => [['AddPage'], ['Output', 'S'], ['Line', 1, 1, 2, 2]],
        'output-destination' => [['AddPage'], ['Output', 'X']], 'image-empty-name' => [['AddPage'], ['Image', '']], 'image-no-extension' => [['AddPage'], ['Image', 'name']], 'image-type' => [['AddPage'], ['Image', 'files/rgb.png', 1, 1, 1, 1, 'bmp']],
        'image-missing-png' => [['AddPage'], ['Image', 'files/missing.png']], 'image-missing-jpg' => [['AddPage'], ['Image', 'files/missing.jpg']], 'image-gif-as-png' => [['AddPage'], ['Image', 'files/plain.gif', 1, 1, 1, 1, 'png']],
        'template-unknown' => [['AddPage'], ['useTemplate', 3]], 'template-page' => [['beginTemplate', 10, 10], ['AddPage']], 'template-link' => [['AddPage'], ['beginTemplate', 10, 10], ['Link', 1, 1, 1, 1, 'https://example.org/']], 'template-set-link' => [['AddLink'], ['AddPage'], ['beginTemplate', 10, 10], ['SetLink', 1]],
        'template-format' => [['AddPage'], ['beginTemplate', 10, 10], ['setPageFormat', 'A4', 'P']], 'template-zero-size' => [['AddPage'], ['beginTemplate', 10, 10], ['endTemplate'], ['getTemplateSize', 0, 0]], 'format-orientation' => [['AddPage'], ['setPageFormat', 'A4', 'portrait']],
        'import-no-source' => [['importPage', 1]], 'import-box' => [$source, ['importPage', 1, 'PageBox']], 'import-page-zero' => [$source, ['importPage', 0]], 'import-page-high' => [$source, ['importPage', 15]], 'import-unknown' => [['AddPage'], ['useImportedPage', 'unknown']],
        'import-negative-size' => [$source, ['importPage', 1], ['getImportedPageSize', result_of(1), -5]], 'import-no-page' => [$source, ['importPage', 1], ['useTemplate', result_of(1)]],
        'source-missing' => [['setSourceFile', 'files/missing.pdf']], 'source-damaged' => [['setSourceFile', 'files/source-damaged.pdf']], 'source-encrypted' => [['setSourceFile', 'protected/protection-print.pdf']], 'source-object-streams' => [['setSourceFile', 'files/template-1.5-object-streams.pdf']],
    ];
    $all = [];
    foreach ($cases as $name => $calls) {
        $all["error-$name"] = in_array($name, ['unit', 'orientation', 'size'], true) ? ['document' => $calls[0], 'calls' => []] : ['calls' => $calls];
    }
    $all['error-source-object-streams']['note'] = 'The free parser cannot read this file. A port should.';

    return $all;
}

/** Fixed random documents over all options. They find rounding differences that a written case misses. */
function random_cases(): array
{
    $words = ['a', 'I', 'fox', 'jumps', 'Übergröße', 'булок', 'żółć', 'responsibility', '(x)', '\\', '0', '{nb}', '12.5%', '—', 'over'];
    $all = [];
    for ($seed = 1; $seed <= 30; $seed++) {
        mt_srand(1000 + $seed);
        [$unit, $scale] = [['mm', 1], ['pt', 72 / 25.4], ['cm', 0.1], ['in', 1 / 25.4]][$seed % 4];
        $number = fn ($low, $high) => round(mt_rand($low * 1000, $high * 1000) / 1000 * $scale, 4);
        $pick = fn (array $list) => $list[mt_rand(0, count($list) - 1)];
        $text = function ($most) use ($words, $pick, $seed) {
            $out = [];
            for ($i = mt_rand(1, $most); $i > 0; $i--) {
                $out[] = $seed % 3 ? $pick($words) : preg_replace('/[^\x20-\x7e]/', 'e', $pick($words));
            }

            return implode(mt_rand(0, 9) ? ' ' : "\n", $out);
        };
        $style = fn () => $pick(['', 'U']);
        $font = fn () => $seed % 3 ? ($pick([0, 1]) ? ['SetFont', 'DejaVu', $style(), mt_rand(8, 60) / 4] : ['SetFont', 'Mono', $pick(['I', 'BI', 'BIU']), mt_rand(8, 60) / 4]) : ['SetFont', $pick(['Helvetica', 'Times', 'Courier']), $pick(['', 'B', 'I', 'BI']).$style(), mt_rand(16, 100) / 4];
        $color = fn () => mt_rand(0, 3) ? [mt_rand(0, 255), mt_rand(0, 255), mt_rand(0, 255)] : [mt_rand(0, 255)];
        $border = fn () => $pick([0, 1, 'L', 'TB', 'LTRB', 'R']);
        $link = fn () => $pick(['', '', 1, 2, 'https://example.org/random']);
        $page = fn () => ['AddPage', $pick(['', 'P', 'L']), $pick(['', 'A5', 'Letter', [$number(90, 300), $number(90, 300)]]), $pick([0, 0, 90, 180, 270])];
        $calls = [['AliasNbPages'], DEJAVU, ...MONO, ['AddLink'], ['AddLink'], $page(), ['SetLink', 1], ['SetLink', 2, $number(0, 80)], $font()];
        for ($i = 0; $i < 30; $i++) {
            $calls[] = match (mt_rand(0, 15)) {
                0 => $font(),
                1 => ['SetTextColor', ...$color()],
                2 => ['SetFillColor', ...$color()],
                3 => ['SetDrawColor', ...$color()],
                4 => ['SetXY', $number(0, 70), $number(0, 70)],
                5 => ['Text', $number(0, 200), $number(0, 200), $text(4)],
                6, 7 => ['Cell', $number(5, 80), $number(1, 20), $text(4), $border(), mt_rand(0, 2), $pick(['L', 'C', 'R']), (bool) mt_rand(0, 1), $link()],
                8, 9 => ['MultiCell', $number(15, 70), $number(3, 9), $text(40), $border(), $pick(['J', 'L', 'C', 'R']), (bool) mt_rand(0, 1)],
                10, 11 => ['Write', $number(3, 9), $text(30), $link()],
                12 => ['Image', $pick(['files/rgb.png', 'files/cmyk.jpg']), $pick([null, $number(0, 90)]), $pick([null, $number(0, 90)]), $pick([0, -72, $number(5, 60)]), $pick([0, 0, $number(5, 60)]), '', $link()],
                13 => $page(),
                14 => ['SetLineWidth', $number(0, 2)],
                15 => ['SetLink', mt_rand(1, 2), $pick([-1, $number(0, 90)])],
            };
        }
        $all[sprintf('random-%02d', $seed)] = ['document' => [$pick(['P', 'L']), $unit, $pick(['A4', 'A5', 'Letter'])], 'calls' => $calls,
            'header' => [['SetFont', 'Times', 'I', 8], ['SetLineWidth', 0.2 * $scale], ['Cell', 0, 5 * $scale, 'Header {page} of {nb}', 'B', 1, 'R']], 'footer' => [['SetY', -12 * $scale], ['SetFont', 'Courier', '', 8], ['Cell', 0, 6 * $scale, '{page}', 0, 0, 'C']]];
    }

    return $all;
}
