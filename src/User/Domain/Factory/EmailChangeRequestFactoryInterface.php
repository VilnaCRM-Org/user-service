<?php

declare(strict_types=1);

namespace App\User\Domain\Factory;

use App\User\Domain\Entity\EmailChangeRequest;

interface EmailChangeRequestFactoryInterface
{
    public function create(
        string $confirmationToken,
        string $cancellationToken,
        string $userID,
        string $oldEmail,
        string $newEmail
    ): EmailChangeRequest;
}
