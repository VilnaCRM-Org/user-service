<?php

declare(strict_types=1);

namespace App\User\Application\Message;

use App\Shared\Application\Bus\Idempotency\IdempotentMessageInterface;
use App\User\Domain\Entity\UserInterface;

final readonly class UserRegisteredMessage implements IdempotentMessageInterface
{
    public function __construct(public UserInterface $user)
    {
    }

    #[\Override]
    public function idempotencyKey(): string
    {
        return $this->user->getId();
    }
}
