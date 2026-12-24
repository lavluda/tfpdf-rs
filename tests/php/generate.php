<?php

// Usage: TFPDF_PHP_DIR=/path/to/Pdf php tests/php/generate.php
// Runs every case against the original PHP classes and writes tests/fixtures/.

require __DIR__.'/bootstrap.php';
require __DIR__.'/reader.php';
require __DIR__.'/assets.php';
require __DIR__.'/cases.php';

/** The application overrides some methods in the middle of the class chain. This goes back to the library ones. */
final class Recorder extends OriginalPdf
{
    public array $case = [];

    private int $column = 0;

    public function Cell($w, $h = 0, $txt = '', $border = 0, $ln = 0, $align = '', $fill = false, $link = '')
    {
        OriginalBasePdf::Cell($w, $h, $txt, $border, $ln, $align, $fill, $link);
    }

    public function MultiCell($w, $h, $txt, $border = 0, $align = 'J', $fill = false)
    {
        OriginalBasePdf::MultiCell($w, $h, $txt, $border, $align, $fill);
    }

    public function Footer()
    {
        foreach ($this->case['footer'] ?? [] as $call) {
            $this->run(str_replace('{page}', $this->PageNo(), $call));
        }
    }

    public function AcceptPageBreak()
    {
        $rule = $this->case['page_break'] ?? null;
        if ($rule === null) {
            return parent::AcceptPageBreak();
        }
        if (isset($rule['columns'])) {
            $this->column = ($this->column + 1) % count($rule['columns']);
            $this->SetXY($rule['columns'][$this->column], $rule['top']);

            return $this->column === 0;
        }
        if (isset($rule['template'])) {
            $x = $this->GetX();
            $this->run(['setSourceFile', $rule['template'][0]]);
            $this->showPage($this->importPage($rule['template'][1]));
            $this->SetXY($x, $rule['top']);
        }

        return false;
    }

    /** Adds a page with the size of the template and draws the template on it. */
    private function showPage(int $template): void
    {
        $size = $this->getTemplateSize($template);
        $this->AddPage($size['w'] > $size['h'] ? 'L' : 'P', [$size['w'], $size['h']]);
        $this->useTemplate($template, 0, 0, $size['w'], $size['h']);
    }

    private int $lastTemplate = 0;

    public function run(array $call): mixed
    {
        $name = array_shift($call);
        $call = array_map(function ($argument) {
            if (is_array($argument) && isset($argument['bytes_hex'])) {
                return hex2bin($argument['bytes_hex']);
            }
            if (is_string($argument) && str_starts_with($argument, 'files/')) {
                return FIXTURES.'/'.($this->case['recorded_with'][$argument] ?? $argument);
            }

            return $argument;
        }, $call);
        if ($name === 'UseImportedPage') {
            $this->showPage($this->lastTemplate);

            return null;
        }
        $result = $this->$name(...$call);
        if ($name === 'importPage') {
            $this->lastTemplate = $result;
        }

        return $result;
    }
}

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

function describe(string $bytes, string $password): array
{
    $pdf = new PdfReader($bytes, $password);
    $tree = $pdf->get($pdf->get($pdf->trailer['Root'])['Pages']);
    $out = ['pdf_version' => $pdf->version(), 'page_count' => count($tree['Kids']), 'pages' => []];
    foreach ($tree['Kids'] as $kid) {
        $page = $pdf->get($kid);
        $links = array_map(fn ($link) => ['rect' => $link['Rect'], 'uri' => latin1($link['A']['URI']->bytes)], $page['Annots'] ?? []);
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
                'resources' => resolved($pdf, $object['Resources']), 'content' => latin1(inflate($object))];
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

function record(string $name, array $case): array
{
    $pdf = new Recorder(...($case['document'] ?? []));
    $pdf->case = $case;
    $pdf->SetCompression(false);
    $steps = [];
    $warnings = [];
    set_error_handler(function ($level, $message) use (&$warnings) {
        $warnings[$message] = true;

        return true;
    }, E_ALL & ~E_DEPRECATED);
    try {
        foreach ($case['calls'] as $call) {
            $result = $pdf->run($call);
            $steps[] = array_filter(['returns' => $result, 'x' => $pdf->GetX(), 'y' => $pdf->GetY(), 'page' => $pdf->PageNo()], fn ($value) => $value !== null);
        }
        $bytes = $pdf->Output('', 'S');
    } catch (Throwable $error) {
        if (empty($case['error'])) {
            throw $error;
        }

        return ['fails_at_call' => count($steps)];
    } finally {
        restore_error_handler();
    }
    if (! empty($case['error'])) {
        throw new RuntimeException("$name was expected to fail");
    }
    if ($warnings) {
        fwrite(STDERR, "$name: ".implode('; ', array_keys($warnings))."\n");
    }
    if (isset($case['user_password']) || str_starts_with($name, 'protection')) {
        file_put_contents(FIXTURES."/protected/$name.pdf", $bytes);
    }

    return ['after_each_call' => $steps] + describe($bytes, $case['user_password'] ?? '');
}

function write_json(string $path, mixed $data): void
{
    file_put_contents($path, json_encode($data, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_PRESERVE_ZERO_FRACTION | JSON_THROW_ON_ERROR)."\n");
}

/** Widths in 1/1000 of the font size, measured with a string of two equal bytes. */
function core_font_widths(): array
{
    $out = [];
    foreach (['courier' => [''], 'helvetica' => ['', 'B', 'I', 'BI'], 'times' => ['', 'B', 'I', 'BI'], 'symbol' => [''], 'zapfdingbats' => ['']] as $family => $styles) {
        foreach ($styles as $style) {
            $pdf = new Recorder('P', 'pt');
            $pdf->SetFont($family, $style, 1000);
            $out[$family.$style] = array_map(fn ($byte) => (int) round($pdf->GetStringWidth(str_repeat(chr($byte), 2)) / 2), range(0, 255));
        }
    }

    return $out;
}

function number_formats(): array
{
    mt_srand(7);
    $values = [0.0, -0.0, 0.005, -0.005, 0.015, 0.025, 0.125, 0.375, 1.005, 2.675, -0.004, -0.0001, 0.5, 1.5, 2.5, 595.275, 841.885, 1e-7, 99999.995, 0.0005, 0.0625, 0.00005, 0.03125, 72 / 25.4];
    for ($i = 0; $i < 300; $i++) {
        $values[] = mt_rand(-2000000, 2000000) / [8, 100, 1000, 25.4, 3][$i % 5] / 10;
    }

    return array_map(fn ($value) => ['value' => $value, 'places' => array_map(fn ($n) => sprintf("%.{$n}F", $value), [2 => 2, 3 => 3, 4 => 4, 5 => 5])], $values);
}

date_default_timezone_set('UTC');
@mkdir(FIXTURES.'/protected');
write_images(FIXTURES.'/files');
write_templates(FIXTURES.'/files');
array_map('unlink', glob(FIXTURES.'/cases/*.json'));
$cases = cases();
foreach ($cases as $name => $case) {
    $expected = record($name, $case);
    unset($case['error']);
    write_json(FIXTURES."/cases/$name.json", ['name' => $name] + $case + ['expected' => $expected]);
}
write_json(FIXTURES.'/core-font-widths.json', core_font_widths());
write_json(FIXTURES.'/number-format.json', number_formats());
echo count($cases)." cases\n";
