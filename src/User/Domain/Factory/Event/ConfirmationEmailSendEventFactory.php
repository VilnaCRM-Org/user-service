<?php

declare(strict_types=1);

namespace App\User\Domain\Factory\Event;

use App\User\Domain\Entity\ConfirmationTokenInterface;
use App\User\Domain\Entity\UserInterface;
use App\User\Domain\Event\ConfirmationEmailSentEvent;
use LogicException;

final class ConfirmationEmailSendEventFactory implements
    ConfirmationEmailSendEventFactoryInterface
{
    #[\Override]
    public function create(
        ConfirmationTokenInterface $token,
        UserInterface $user,
        string $eventID,
    ): ConfirmationEmailSentEvent {
        return new ConfirmationEmailSentEvent(
            $token->getPlainToken() ?? throw new LogicException(
                'The plaintext confirmation token exists only on an issued token.'
            ),
            $user->getEmail(),
            $eventID,
        );
    }
}
