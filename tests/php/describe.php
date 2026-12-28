<?php

// Turns a finished PDF into the values of the fixtures.

/** One character per byte, U+0000 to U+00FF, so binary text stays readable in JSON. */
function latin1(string $bytes): string
{
    return mb_convert_encoding($bytes, 'UTF-8', 'ISO-8859-1');
}

function inflate(array $stream): string
{
    return ($stream['Filter'] ?? null) === '/FlateDecode' ? gzuncompress($stream['stream']) : $stream['stream'];
}

function describe_font(PdfReader $pdf, array $font): array
{
    $out = ['subtype' => $font['Subtype'], 'base_font' => $font['BaseFont'], 'encoding' => $font['Encoding'] ?? null];
    if (isset($font['FontDescriptor'])) {
        // From a font definition file.
        return ['base_font' => $font['BaseFont'], 'entries' => resolved($pdf, $font)];
    }
    if ($font['Subtype'] !== '/Type0') {
        return $out;
    }
    $descendant = $pdf->get($font['DescendantFonts'][0]);
    $descriptor = $pdf->get($descendant['FontDescriptor']);
    $program = $pdf->get($descriptor['FontFile2']);
    unset($descriptor['FontFile2'], $descriptor['Type']);
    $map = inflate($pdf->get($descendant['CIDToGIDMap']));
    $widths = [];
    for ($i = 0; $i < count($descendant['W']);) {
        [$first, $next] = [$descendant['W'][$i], $descendant['W'][$i + 1]];
        if (is_array($next)) {
            foreach ($next as $offset => $width) {
                $widths[$first + $offset] = $width;
            }
            $i += 2;
        } else {
            $widths += array_fill($first, $next - $first + 1, $descendant['W'][$i + 2]);
            $i += 3;
        }
    }
    $glyphs = [];
    foreach (unpack('n*', $map) as $position => $glyph) {
        if ($glyph !== 0) {
            $glyphs[$position - 1] = $widths[$position - 1] ?? $descendant['DW'];
        }
    }

    return $out + ['default_width' => $descendant['DW'], 'descriptor' => $descriptor, 'widths_of_embedded_characters' => $glyphs, 'font_program_starts_with' => bin2hex(substr(inflate($program), 0, 4))];
}

function describe_image(PdfReader $pdf, array $image): array
{
    $space = $image['ColorSpace'];
    $flate = $image['Filter'] === '/FlateDecode';
    $out = ['width' => $image['Width'], 'height' => $image['Height'], 'bits' => $image['BitsPerComponent'], 'filter' => $image['Filter'], 'decode_parms' => $image['DecodeParms'] ?? null,
        'color_space' => is_array($space) ? '/Indexed' : $space, 'mask' => $image['Mask'] ?? null, 'data_base64' => base64_encode($flate ? gzuncompress($image['stream']) : $image['stream'])];
    if (isset($image['Decode'])) {
        $out['decode'] = $image['Decode'];
    }
    if (is_array($space)) {
        $out += ['palette_base' => $space[1], 'palette_last_index' => $space[2], 'palette_hex' => bin2hex(inflate($pdf->get($space[3])))];
    }
    if (isset($image['SMask'])) {
        $out['soft_mask'] = describe_image($pdf, $pdf->get($image['SMask']));
    }

    return $out;
}

/** The value with all references followed. A stream keeps its dictionary and gets a hash of its data. */
function resolved(PdfReader $pdf, mixed $value): mixed
{
    $value = $pdf->get($value);
    if ($value instanceof PdfText) {
        return ['string' => latin1($value->bytes)];
    }
    if (! is_array($value)) {
        return $value;
    }
    if (isset($value['stream'])) {
        $value['stream'] = ['sha256' => hash('sha256', $value['stream'])];
        unset($value['Length']);
    }

    return array_map(fn ($item) => is_array($item) && isset($item['sha256']) ? $item : resolved($pdf, $item), $value);
}

/** The target of a link: an address, or a page (from 1, null when it does not exist) with a position. */
function describe_link(array $link, array $pages): array
{
    if (isset($link['Dest'])) {
        $page = array_search($link['Dest'][0], $pages);

        return ['rect' => $link['Rect'], 'page' => $page === false ? null : $page + 1, 'destination' => array_slice($link['Dest'], 1)];
    }

    return ['rect' => $link['Rect'], 'uri' => latin1($link['A']['URI']->bytes)];
}

function describe(string $bytes, string $password): array
{
    $pdf = new PdfReader($bytes, $password);
    $tree = $pdf->get($pdf->get($pdf->trailer['Root'])['Pages']);
    $out = ['pdf_version' => $pdf->version(), 'page_count' => count($tree['Kids']), 'pages' => []];
    foreach ($tree['Kids'] as $kid) {
        $page = $pdf->get($kid);
        $links = array_map(fn ($link) => describe_link($pdf->get($link), $tree['Kids']), $page['Annots'] ?? []);
        $out['pages'][] = ['media_box' => $page['MediaBox'] ?? $tree['MediaBox'], 'links' => $links, 'content' => latin1(inflate($pdf->get($page['Contents'])))];
        $resources = $pdf->get($page['Resources']);
    }
    foreach ($resources['Font'] ?? [] as $name => $font) {
        $out['fonts'][$name] = describe_font($pdf, $pdf->get($font));
    }
    foreach ($resources['XObject'] ?? [] as $name => $object) {
        $object = $pdf->get($object);
        if ($object['Subtype'] === '/Image') {
            $out['images'][$name] = describe_image($pdf, $object);
        } else {
            $out['templates'][$name] = ['bbox' => $object['BBox'], 'matrix' => $object['Matrix'] ?? null, 'group' => $object['Group'] ?? null,
                'resources' => ($object['Resources'] ?? null) == $page['Resources'] ? 'shared' : resolved($pdf, $object['Resources'] ?? null), 'content' => latin1(inflate($object))];
        }
    }
    $info = $pdf->get($pdf->trailer['Info']);
    unset($info['CreationDate']);
    $out['metadata'] = array_map(fn ($text) => latin1($text->bytes), $info);
    if (isset($pdf->trailer['Encrypt'])) {
        $encrypt = $pdf->get($pdf->trailer['Encrypt']);
        $out['encryption'] = ['V' => $encrypt['V'], 'R' => $encrypt['R'], 'P' => $encrypt['P'], 'O_hex' => bin2hex($encrypt['O']->bytes), 'U_hex' => bin2hex($encrypt['U']->bytes)];
    }

    return $out;
}

function write_json(string $path, mixed $data): void
{
    file_put_contents($path, json_encode($data, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_PRESERVE_ZERO_FRACTION | JSON_THROW_ON_ERROR)."\n");
}
