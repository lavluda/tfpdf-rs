<?php

// A small PDF reader. It reads the finished file, so the fixtures record output and not inner state.

final class PdfRef
{
    public function __construct(public int $id) {}
}

final class PdfText
{
    public function __construct(public string $bytes) {}
}

final class PdfReader
{
    private int $at = 0;

    private array $offsets = [];

    private ?string $key = null;

    public array $trailer;

    public function __construct(private string $data, string $userPassword = '')
    {
        preg_match('/startxref\s+(\d+)\s+%%EOF\s*$/', $data, $match);
        $this->at = (int) $match[1] + 4;
        [$first, $count] = [$this->value(), $this->value()];
        for ($id = $first; $id < $first + $count; $id++) {
            [$offset, , $type] = [$this->value(), $this->value(), $this->word()];
            if ($type === 'n') {
                $this->offsets[$id] = $offset;
            }
        }
        $this->word();
        $this->trailer = $this->value();
        if (isset($this->trailer['Encrypt'])) {
            $this->unlock($this->trailer['Encrypt'], $userPassword);
        }
    }

    public function version(): string
    {
        return substr($this->data, 5, 3);
    }

    /** Follows references. A stream becomes its dictionary with the bytes under the key "stream". */
    public function get(mixed $value): mixed
    {
        return $value instanceof PdfRef ? $this->object($value->id) : $value;
    }

    private function object(int $id): mixed
    {
        $this->at = $this->offsets[$id];
        [$this->value(), $this->value(), $this->word()];
        $value = $this->value();
        if (is_array($value) && $this->peek('stream')) {
            $this->at += 6;
            $this->at += $this->data[$this->at] === "\r" ? 2 : 1;
            $start = $this->at;
            $length = $this->get($value['Length']);
            $value['stream'] = substr($this->data, $start, $length);
        }

        return $this->key === null || $id === ($this->trailer['Encrypt']->id ?? 0) ? $value : $this->decrypt($value, $id);
    }

    private function decrypt(mixed $value, int $id): mixed
    {
        $rc4 = fn ($bytes) => rc4(substr(md5($this->key.substr(pack('V', $id), 0, 3)."\0\0", true), 0, 10), $bytes);
        if ($value instanceof PdfText) {
            return new PdfText($rc4($value->bytes));
        }
        if (is_array($value)) {
            foreach ($value as $name => $item) {
                $value[$name] = $name === 'stream' ? $rc4($item) : $this->decrypt($item, $id);
            }
        }

        return $value;
    }

    /** Standard security handler, revision 2, empty file identifier. */
    private function unlock(PdfRef $ref, string $password): void
    {
        $encrypt = $this->get($ref);
        $pad = hex2bin('28BF4E5E4E758A4164004E56FFFA01082E2E00B6D0683E802F0CA9FE6453697A');
        $key = substr(md5(substr($password.$pad, 0, 32).$encrypt['O']->bytes.pack('V', $encrypt['P']), true), 0, 5);
        if (rc4($key, $pad) !== $encrypt['U']->bytes) {
            throw new RuntimeException('The user password does not open the file');
        }
        $this->key = $key;
    }

    private function skip(): void
    {
        $this->at += strspn($this->data, "\0\t\n\f\r ", $this->at);
    }

    private function peek(string $word): bool
    {
        $this->skip();

        return substr($this->data, $this->at, strlen($word)) === $word;
    }

    private function word(): string
    {
        $this->skip();
        $length = strcspn($this->data, "\0\t\n\f\r ()<>[]{}/%", $this->at);
        $word = substr($this->data, $this->at, $length);
        $this->at += $length;

        return $word;
    }

    private function value(): mixed
    {
        if ($this->peek('<<')) {
            $this->at += 2;
            $dict = [];
            while (! $this->peek('>>')) {
                $name = substr($this->value(), 1);
                $dict[$name] = $this->value();
            }
            $this->at += 2;

            return $dict;
        }
        $char = $this->data[$this->at];
        if ($char === '[') {
            $this->at++;
            $list = [];
            while (! $this->peek(']')) {
                $list[] = $this->value();
            }
            $this->at++;

            return $list;
        }
        if ($char === '/') {
            $this->at++;

            return '/'.$this->word();
        }
        if ($char === '<') {
            $end = strpos($this->data, '>', $this->at);
            $hex = preg_replace('/\s/', '', substr($this->data, $this->at + 1, $end - $this->at - 1));
            $this->at = $end + 1;

            return new PdfText(hex2bin($hex.(strlen($hex) % 2 ? '0' : '')));
        }
        if ($char === '(') {
            return $this->literal();
        }
        $word = $this->word();
        if (preg_match('/\G\s+\d+\s+R\b/', $this->data, $match, 0, $this->at) && ctype_digit($word)) {
            $this->at += strlen($match[0]);

            return new PdfRef((int) $word);
        }

        return match ($word) {
            'true' => true, 'false' => false, 'null' => null, default => $word + 0,
        };
    }

    private function literal(): PdfText
    {
        $out = '';
        $depth = 1;
        for ($this->at++; ; $this->at++) {
            $char = $this->data[$this->at];
            if ($char === '\\') {
                $next = $this->data[++$this->at];
                if (ctype_digit($next)) {
                    preg_match('/\G[0-7]{1,3}/', $this->data, $match, 0, $this->at);
                    $out .= chr(octdec($match[0]) & 255);
                    $this->at += strlen($match[0]) - 1;
                } else {
                    $out .= ['n' => "\n", 'r' => "\r", 't' => "\t", 'b' => "\x08", 'f' => "\f"][$next] ?? $next;
                }

                continue;
            }
            $depth += ($char === '(') - ($char === ')');
            if ($depth === 0) {
                $this->at++;

                return new PdfText($out);
            }
            $out .= $char;
        }
    }
}

function rc4(string $key, string $data): string
{
    $state = range(0, 255);
    for ($i = $j = 0; $i < 256; $i++) {
        $j = ($j + $state[$i] + ord($key[$i % strlen($key)])) & 255;
        [$state[$i], $state[$j]] = [$state[$j], $state[$i]];
    }
    for ($n = $i = $j = 0; $n < strlen($data); $n++) {
        $i = ($i + 1) & 255;
        $j = ($j + $state[$i]) & 255;
        [$state[$i], $state[$j]] = [$state[$j], $state[$i]];
        $data[$n] = $data[$n] ^ chr($state[($state[$i] + $state[$j]) & 255]);
    }

    return $data;
}
