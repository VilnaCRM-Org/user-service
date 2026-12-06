<?php

declare(strict_types=1);

namespace App\Shared\Domain\ValueObject;

enum GuardOutcome: string
{
    case Processed = 'processed';
    case Skipped = 'skipped';
    case Busy = 'busy';
}
