<?php

declare(strict_types=1);

namespace App\User\Application\Message;

use App\Shared\Application\DTO\BusEnvelope;

final readonly class PublishAccountNotificationMessage
{
    public function __construct(public BusEnvelope $envelope)
    {
    }
}
