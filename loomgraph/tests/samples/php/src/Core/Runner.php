<?php

namespace App\Core;

use App\Util\Strings;
use function App\Util\trim_all;
use Psr\Log\LoggerInterface;

require_once __DIR__ . '/../Util/functions.php';

class Runner extends Base implements Plugin
{
    public function run(): void
    {
        $this->start(Strings::MAX);
        $this->log(Strings::upper(trim_all(' go ')));
        self::make()->help(1);
    }

    public function name(): string
    {
        return 'runner';
    }

    private function start(int $width): void
    {
    }

    public static function make(): Helper
    {
        return new Helper();
    }
}

class Helper
{
    public function help(int $n): void
    {
    }
}
