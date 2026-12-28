<?php

// Usage: TFPDF_DIR=<setasign/tfpdf> FPDI_DIR=<setasign/fpdi> php tests/php/generate-1.33.php [--compare]
// Records the official tFPDF 1.33 with FPDI 2.6 in tests/fixtures/tfpdf-1.33/.
// With --compare it records nothing. It runs the inputs of tests/fixtures/cases/ and prints what differs.

error_reporting(E_ALL & ~E_DEPRECATED);
date_default_timezone_set('UTC');
foreach (['TFPDF_DIR' => 'tfpdf.php', 'FPDI_DIR' => 'src/FpdiTrait.php'] as $name => $file) {
    if (! is_file(getenv($name)."/$file")) {
        fwrite(STDERR, "Set $name to the folder that holds $file.\n");
        exit(1);
    }
    define($name, rtrim(getenv($name), '/'));
}
define('FIXTURES', dirname(__DIR__).'/fixtures');
define('WORK', sys_get_temp_dir().'/tfpdf-fixtures-'.getmypid());

// The library writes cache files next to the fonts, so it gets a copy of them.
mkdir(WORK.'/unifont', 0700, true);
register_shutdown_function(fn () => exec('rm -rf '.escapeshellarg(WORK)));
foreach (glob(TFPDF_DIR.'/font/*.php') as $file) {
    copy($file, WORK.'/'.basename($file));
}
foreach (['DejaVuSans.ttf', 'DejaVuSansMono-Oblique.ttf', 'DejaVuSansMono-BoldOblique.ttf'] as $font) {
    if (! is_file(FIXTURES."/files/$font")) {
        copy(TFPDF_DIR."/font/unifont/$font", FIXTURES."/files/$font");
        chmod(FIXTURES."/files/$font", 0644);
    }
    copy(FIXTURES."/files/$font", WORK."/unifont/$font");
}
foreach (glob(FIXTURES.'/files/definitions/*') as $file) {
    copy($file, WORK.'/'.basename($file));
}
define('FPDF_FONTPATH', WORK.'/');

require TFPDF_DIR.'/font/unifont/ttfonts.php';
require TFPDF_DIR.'/tfpdf.php';
spl_autoload_register(function ($class) {
    $file = FPDI_DIR.'/src/'.str_replace('\\', '/', substr($class, strlen('setasign\\Fpdi\\'))).'.php';
    if (str_starts_with($class, 'setasign\\Fpdi\\') && is_file($file)) {
        require $file;
    }
});
require __DIR__.'/reader.php';
require __DIR__.'/describe.php';
require __DIR__.'/assets.php';
require __DIR__.'/assets-1.33.php';
require __DIR__.'/cases-1.33.php';

final class Recorder extends \setasign\Fpdi\Tfpdf\Fpdi
{
    public array $case = [];

    public array $results = [];

    private int $column = 0;

    private string $lastImport = '';

    public function Header()
    {
        $this->runAll('header');
    }

    public function Footer()
    {
        $this->runAll('footer');
    }

    private function runAll(string $hook): void
    {
        foreach ($this->case[$hook] ?? [] as $call) {
            $this->run(array_map(fn ($argument) => is_string($argument) ? str_replace('{page}', $this->PageNo(), $argument) : $argument, $call));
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

    private function showPage(int|string $template): void
    {
        $size = $this->getTemplateSize($template);
        $this->AddPage($size['orientation'], [$size['width'], $size['height']]);
        $this->useTemplate($template);
    }

    public function run(array $call): mixed
    {
        $name = array_shift($call);
        $call = array_map(fn ($argument) => match (true) {
            is_array($argument) && isset($argument['bytes_hex']) => hex2bin($argument['bytes_hex']),
            is_array($argument) && isset($argument['result_of']) => $this->results[$argument['result_of']],
            is_string($argument) && preg_match('~^(files|protected)/~', $argument) => FIXTURES.'/'.$argument,
            default => $argument,
        }, $call);
        if ($name === 'UseImportedPage') {
            $this->showPage($this->lastImport);

            return null;
        }

        $result = $this->$name(...$call);
        if ($name === 'importPage') {
            $this->lastImport = $result;
        }

        return $result;
    }
}

/** Page ids depend on the path of the file, so they become the index of the first call that returned them. */
function portable(mixed $result, array $results): mixed
{
    if (is_string($result) && str_starts_with($result, '%PDF')) {
        return ['pdf' => true];
    }
    if (is_string($result) && preg_match('/^[0-9a-f]{32}\|/', $result)) {
        return ['page_id_of_call' => array_search($result, $results, true)];
    }
    if (is_array($result)) {
        // The list form repeats the width and the height.
        unset($result[0], $result[1]);
    }

    return $result;
}

/** What only the cases of 1.33 record. A key is absent when the file does not have it. */
function describe_more(string $bytes, array $out): array
{
    $pdf = new PdfReader($bytes);
    $catalog = $pdf->get($pdf->trailer['Root']);
    $kids = $pdf->get($catalog['Pages'])['Kids'];
    if (isset($catalog['OpenAction'])) {
        $out['open_action'] = ['page' => array_search($catalog['OpenAction'][0], $kids) + 1, 'destination' => array_slice($catalog['OpenAction'], 1)];
    }
    if (isset($catalog['PageLayout'])) {
        $out['page_layout'] = $catalog['PageLayout'];
    }
    foreach ($kids as $i => $kid) {
        $page = $pdf->get($kid);
        $out['pages'][$i] += array_filter([
            'rotate' => $page['Rotate'] ?? null, 'group' => $page['Group'] ?? null,
            'compressed' => isset($pdf->get($page['Contents'])['Filter']) ?: null,
        ], fn ($value) => $value !== null);
        foreach ($page['Annots'] ?? [] as $j => $link) {
            $entries = array_diff_key($pdf->get($link), array_flip(['Type', 'Subtype', 'Rect', 'A', 'Dest']));
            $out['pages'][$i]['links'][$j]['entries'] = resolved($pdf, $entries);
        }
        $objects = $pdf->get($page['Resources'])['XObject'] ?? [];
    }
    foreach ($objects ?? [] as $name => $object) {
        $object = $pdf->get($object);
        if ($object['Subtype'] === '/Form' && isset($object['Filter'])) {
            $out['templates'][$name]['filter'] = $object['Filter'];
        }
    }

    return $out;
}

/** @return array{0: array, 1: ?string} the result and the finished file */
function record(array $case): array
{
    $steps = [];
    $warned = false;
    set_error_handler(function ($level, $message) use (&$warned) {
        if (! (error_reporting() & $level)) {
            return true;
        }

        return $warned = true;
    }, E_ALL & ~E_DEPRECATED);
    $done = -1;
    try {
        $pdf = new Recorder(...($case['document'] ?? []));
        $pdf->case = $case;
        $pdf->SetCompression(false);
        $done = 0;
        foreach ($case['calls'] as $call) {
            $result = $pdf->run($call);
            $pdf->results[] = $result;
            $steps[] = array_filter(['returns' => portable($result, $pdf->results), 'x' => $pdf->GetX(), 'y' => $pdf->GetY(), 'page' => $pdf->PageNo()], fn ($value) => $value !== null);
            $done++;
        }
        $bytes = $pdf->Output('S');
    } catch (Throwable $error) {
        // The path in a message is local.
        $message = str_replace([FIXTURES.'/', WORK.'/'], '', $error->getMessage());

        return [['fails_at_call' => $done, 'error' => $message], null];
    } finally {
        restore_error_handler();
    }

    return [['after_each_call' => $steps] + describe_more($bytes, describe($bytes, '')) + ($warned ? ['php_warning' => true] : []), $bytes];
}

/** Runs one Output call in a web environment, where the library also sends headers. */
function output_variant(array $arguments, string $before = ''): array
{
    $script = WORK.'/output.php';
    $target = WORK.'/out.pdf';
    @unlink($target);
    $code = '<?php error_reporting(0); define("FPDF_FONTPATH", '.var_export(WORK.'/', true).'); chdir('.var_export(WORK, true).');'
        .'require '.var_export(TFPDF_DIR.'/tfpdf.php', true).'; ob_start(); echo '.var_export($before, true).'; $pdf = new tFPDF(); try { $r = $pdf->Output(...'.var_export($arguments, true).'); }'
        .'catch (Exception $e) { ob_clean(); header("X-Error: ".$e->getMessage()); $r = ""; } header("X-Returns: ".(str_starts_with($r, "%PDF") ? "pdf" : "empty string"));';
    file_put_contents($script, $code);
    [$head, $body] = explode("\r\n\r\n", shell_exec(escapeshellarg(dirname(PHP_BINARY).'/php-cgi').' '.escapeshellarg($script)), 2);
    $headers = [];
    foreach (explode("\r\n", $head) as $line) {
        [$name, $value] = explode(': ', $line, 2);
        $headers[$name] = $value;
    }
    $error = $headers['X-Error'] ?? null;
    $returns = $headers['X-Returns'];
    unset($headers['X-Error'], $headers['X-Returns'], $headers['X-Powered-By']);

    $arguments = array_map(fn ($value) => is_string($value) && ! mb_check_encoding($value, 'UTF-8') ? bytes($value) : $value, $arguments);

    return ['arguments' => $arguments] + ($before === '' ? [] : ['already_sent' => $before])
        + ($error !== null ? ['error' => $error] : ['returns' => $returns, 'sends_pdf' => str_starts_with($body, '%PDF'), 'writes_file' => is_file($target), 'headers' => $headers]);
}

function document_facts(): array
{
    $dates = [];
    foreach (['UTC', 'Asia/Dhaka', 'America/New_York'] as $zone) {
        date_default_timezone_set($zone);
        $pdf = new tFPDF();
        $bytes = $pdf->Output('S');
        $reader = new PdfReader($bytes);
        $date = $reader->get($reader->trailer['Info'])['CreationDate']->bytes;
        $dates[$zone] = preg_replace('/(?<=D:)\d{14}/', 'YYYYMMDDHHMMSS', $date);
    }
    date_default_timezone_set('UTC');
    $page = $reader->get($reader->get($reader->get($reader->trailer['Root'])['Pages'])['Kids'][0]);

    return [
        'creation_date' => $dates,
        'default_page_filter' => $reader->get($page['Contents'])['Filter'],
        'output' => [
            output_variant([]), output_variant(['S']), output_variant(['s']), output_variant(['I', 'report.pdf']), output_variant(['D', 'report.pdf']), output_variant(['D', "caf\xe9.pdf"]),
            output_variant(['D', 'żółć (1).pdf', true]), output_variant(['F', 'out.pdf']), output_variant(['out.pdf', 'F']), output_variant(['F', 'missing/out.pdf']), output_variant(['X']),
            output_variant(['I'], " \n"), output_variant(['I'], 'text'), output_variant(['S'], 'text'),
        ],
    ];
}

/** Rewrites a call of the old classes for FPDI 2: page ids are strings, and "no size" is null instead of 0. */
function adapted_calls(array $calls): array
{
    $out = [];
    $templates = [];
    $seen = [];
    $file = '';
    foreach ($calls as $index => $call) {
        if ($call[0] === 'SetProtection') {
            $call = ['PageNo'];
        } elseif ($call[0] === 'setSourceFile') {
            $file = $call[1] = str_replace('-object-streams', '-classic', $call[1]);
        } elseif ($call[0] === 'importPage' && ! isset($seen["$file $call[1]"])) {
            $seen["$file $call[1]"] = true;
            $templates[] = $index;
        } elseif ($call[0] === 'getTemplateSize' || $call[0] === 'useTemplate') {
            $call[1] = ['result_of' => $templates[$call[1] - 1]];
            for ($i = $call[0] === 'useTemplate' ? 4 : 2; $i < count($call); $i++) {
                $call[$i] = $call[$i] ?: null;
            }
        }
        $out[] = $call;
    }

    return $out;
}

/** Removes the kinds of difference that SPEC.md lists, so that --compare shows only what is left. */
function without_known_differences(array $result): array
{
    unset($result['error'], $result['encryption'], $result['metadata']['Producer']);
    foreach ($result['pages'] ?? [] as $i => $page) {
        // Line feed and tab with an escape, a template on four lines, and the place of a lone zero.
        $content = preg_replace_callback('/\\\\(.)/s', fn ($match) => ['n' => "\n", 't' => "\t"][$match[1]] ?? $match[0], $page['content']);
        $content = preg_replace('~(q 0 J 1 w 0 j 0 G 0 g)\nq (.*) cm\n/TPL(\d+) Do Q\nQ\n~', "$1 $2 cm /TPL$3 Do Q\n", $content, -1, $old);
        $content = preg_replace_callback('~/TPL(\d+)~', fn ($match) => '/TPL'.($match[1] + ($old ? 0 : 1)), $content);
        $result['pages'][$i] = ['content' => preg_replace('/BT \S+ (\S+ Td \(0\) Tj)/', 'BT $1', $content), 'media_box' => $page['media_box'],
            'links' => array_map(fn ($link) => array_diff_key($link, ['entries' => 0]), $page['links'])];
    }
    foreach ($result['templates'] ?? [] as $name => $template) {
        $result['templates'][$name] = ['content' => rtrim(preg_replace('/\n ?\n?(?=\/GS1)/', "\n", $template['content']))] + array_diff_key($template, ['filter' => 0]);
    }
    if (isset($result['templates']['TPL0'])) {
        $result['templates'] = array_combine(array_map(fn ($name) => 'TPL'.(substr($name, 3) + 1), array_keys($result['templates'])), $result['templates']);
    }
    foreach ($result['after_each_call'] ?? [] as $i => $step) {
        if (is_array($step['returns'] ?? null)) {
            unset($step['returns']['orientation']);
            $result['after_each_call'][$i]['returns'] = isset($step['returns']['page_id_of_call']) ? null : array_values($step['returns']);
        }
    }

    return $result;
}

/** @return list<string> */
function differences(mixed $old, mixed $new, string $path = ''): array
{
    if (is_array($old) && is_array($new)) {
        $all = [];
        foreach ($old + $new as $key => $_) {
            array_push($all, ...differences($old[$key] ?? null, $new[$key] ?? null, "$path/$key"));
        }

        return $all;
    }
    if (is_string($old) && is_string($new) && $old !== $new && str_contains($old, "\n")) {
        [$a, $b] = [explode("\n", $old), explode("\n", $new)];
        for ($i = 0; ($a[$i] ?? null) === ($b[$i] ?? null); $i++);

        return ["$path line $i of ".count($a).' and '.count($b).': '.json_encode([$a[$i] ?? null, $b[$i] ?? null], JSON_UNESCAPED_SLASHES)];
    }

    return $old === $new || (is_numeric($old) && is_numeric($new) && $old == $new) ? [] : ["$path: ".json_encode([$old, $new], JSON_UNESCAPED_SLASHES)];
}

if (in_array('--compare', $argv, true)) {
    foreach (glob(FIXTURES.'/cases/*.json') as $file) {
        $case = json_decode(file_get_contents($file), true);
        $case['calls'] = adapted_calls($case['calls']);
        [$new] = record($case);
        [$old, $new] = [without_known_differences($case['expected']), without_known_differences(json_decode(json_encode($new), true))];
        echo $case['name']."\n";
        foreach (differences($old, $new) as $line) {
            echo '    '.mb_substr($line, 0, 400)."\n";
        }
    }
    exit;
}

$dir = FIXTURES.'/tfpdf-1.33';
@mkdir($dir);
write_extra_images(FIXTURES.'/files');
write_source_pdfs(FIXTURES.'/files');
array_map('unlink', glob("$dir/*.json"));
$cases = cases();
$wrong = 0;
foreach ($cases as $name => $case) {
    [$expected, $bytes] = record($case);
    if (isset($expected['fails_at_call']) !== str_starts_with($name, 'error-')) {
        fwrite(STDERR, "$name: ".($expected['error'] ?? 'was expected to fail')."\n");
        $wrong++;
    }
    if (isset($expected['php_warning'])) {
        echo "warning in $name\n";
    }
    if ($bytes !== null && getenv('KEEP_PDF')) {
        file_put_contents(getenv('KEEP_PDF')."/$name.pdf", $bytes);
    }
    write_json("$dir/$name.json", ['name' => $name] + $case + ['expected' => $expected]);
}
write_json(FIXTURES.'/tfpdf-1.33-facts.json', document_facts());
echo count($cases)." cases\n";
exit($wrong ? 1 : 0);
