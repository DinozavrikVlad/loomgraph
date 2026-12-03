<?php

namespace App\Util;

final class Strings
{
    public const MAX = 80;

    public static function upper(string $s): string
    {
        return strtoupper($s);
    }
}
