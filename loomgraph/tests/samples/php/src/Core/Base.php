<?php

namespace App\Core;

abstract class Base
{
    abstract public function run(): void;

    protected function log(string $line): void
    {
        echo $line;
    }
}

interface Plugin extends Named
{
    public function run(): void;
}

interface Named
{
    public function name(): string;
}
