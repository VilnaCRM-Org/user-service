<?php

declare(strict_types=1);

namespace App\Shared\Application\Bus\Idempotency;

interface SelfGuardedMessageInterface extends IdempotentMessageInterface
{
}
