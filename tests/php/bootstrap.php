<?php

// Loads the original PHP classes from TFPDF_PHP_DIR and stubs the framework helpers they call.
// Everything they write goes to a temporary directory.

error_reporting(E_ALL & ~E_DEPRECATED);
$source = getenv('TFPDF_PHP_DIR');
if (! $source || ! is_dir($source)) {
    fwrite(STDERR, "Set TFPDF_PHP_DIR to the folder with Tfpdf/ and Fpdi/.\n");
    exit(1);
}

define('SOURCE_DIR', rtrim($source, '/'));
define('FIXTURES', dirname(__DIR__).'/fixtures');
define('WORK', sys_get_temp_dir().'/tfpdf-fixtures-'.getmypid());
define('STUB_OWNER_PASSWORD', 'default-owner');

mkdir(WORK.'/fonts/unifont', 0700, true);
mkdir(WORK.'/storage', 0700, true);
foreach (glob(SOURCE_DIR.'/Tfpdf/font/{courier,helvetica,times,symbol,zapfdingbats}*.php', GLOB_BRACE) as $file) {
    copy($file, WORK.'/fonts/'.basename($file));
}
copy(FIXTURES.'/files/DejaVuSans.ttf', WORK.'/fonts/unifont/DejaVuSans.ttf');
register_shutdown_function(fn () => exec('rm -rf '.escapeshellarg(WORK)));

function module_path($module, $path)
{
    return WORK.'/fonts/';
}

function storage_path($path = '')
{
    return WORK.'/storage/'.$path;
}

function config($key, $default = null)
{
    return STUB_OWNER_PASSWORD;
}

function abort($status, $message = '')
{
    throw new RuntimeException($message);
}

final class SilentLog
{
    public static function __callStatic($name, $arguments)
    {
        return 0;
    }
}

// The namespace of the originals depends on the application, so read it from the source.
preg_match('/^namespace (.+)\\\\Tfpdf;/m', file_get_contents(SOURCE_DIR.'/Tfpdf/Tfpdf.php'), $match);
define('SOURCE_NAMESPACE', $match[1]);
class_alias(SilentLog::class, dirname_of_namespace(SOURCE_NAMESPACE).'\\Debug\\PdfDebugLog');

function dirname_of_namespace(string $namespace): string
{
    return substr($namespace, 0, strrpos($namespace, '\\'));
}

spl_autoload_register(function ($class) {
    if (str_starts_with($class, SOURCE_NAMESPACE.'\\')) {
        $file = SOURCE_DIR.str_replace('\\', '/', substr($class, strlen(SOURCE_NAMESPACE))).'.php';
        if (is_file($file)) {
            require_once $file;
        }
    }
});
set_include_path(SOURCE_DIR.'/Fpdi');
class_alias(SOURCE_NAMESPACE.'\\Fpdi\\Fpdi_protection', 'OriginalPdf');
class_alias(SOURCE_NAMESPACE.'\\Tfpdf\\Tfpdf', 'OriginalBasePdf');
