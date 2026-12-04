<?php

declare(strict_types=1);

namespace App\User\Domain\Factory;

use App\User\Domain\Entity\ConfirmationTokenInterface;

interface ConfirmationTokenFactoryInterface
{
    public function create(string $userID): ConfirmationTokenInterface;

    /**
     * Issues a fresh token for the same user as $previous, carrying over the
     * send attempts and the next allowed send time so that rotating the token
     * cannot be used to bypass the resend throttling.
     */
    public function rotate(
        ConfirmationTokenInterface $previous
    ): ConfirmationTokenInterface;
}
