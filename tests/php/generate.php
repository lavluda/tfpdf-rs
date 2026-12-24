<?php

// Usage: TFPDF_PHP_DIR=/path/to/Pdf php tests/php/generate.php
// Runs every case against the original PHP classes and writes tests/fixtures/.

require __DIR__.'/bootstrap.php';
require __DIR__.'/reader.php';
require __DIR__.'/describe.php';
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
