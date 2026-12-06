<?php

declare(strict_types=1);

namespace App\Shared\Domain\ValueObject;

enum ClaimResult: string
{
    case Claimed = 'claimed';
    case AlreadyProcessed = 'already_processed';
    case Busy = 'busy';
}
