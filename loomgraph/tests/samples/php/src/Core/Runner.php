<?php

namespace App\Core;

use App\Util\Strings;
use function App\Util\trim_all;
use Psr\Log\LoggerInterface;

require_once __DIR__ . '/../Util/functions.php';

class Runner extends Base implements Plugin
{
    private Helper $helper;

    public function run(): void
    {
        $this->start(Strings::MAX);
        $this->log(Strings::upper(trim_all(' go ')));
        self::make()->help(1);
    }

    public function assist(): void
    {
        $local = new Helper();
        $local->help(2);
    }

    public function assistField(): void
    {
        $this->helper->help(3);
    }

    public function chain(): void
    {
        (new Helper())->again()->help(4);
    }

    public function fromCall(): void
    {
        $made = self::make();
        $made->help(5);
    }

    public function report(LoggerInterface $logger): void
    {
        $logger->log('info', 'done');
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

    public function again(): static
    {
        return $this;
    }
}
