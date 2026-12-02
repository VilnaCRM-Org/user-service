<?php

declare(strict_types=1);

namespace App\User\Domain\Factory;

use App\User\Domain\Entity\EmailChangeRequest;
use DateTimeImmutable;

final readonly class EmailChangeRequestFactory implements
    EmailChangeRequestFactoryInterface
{
    private const EXPIRATION = '+24 hours';

    #[\Override]
    public function create(
        string $confirmationToken,
        string $cancellationToken,
        string $userID,
        string $oldEmail,
        string $newEmail
    ): EmailChangeRequest {
        $createdAt = new DateTimeImmutable();

        return new EmailChangeRequest(
            $this->hash($confirmationToken),
            $this->hash($cancellationToken),
            $userID,
            $oldEmail,
            $newEmail,
            $createdAt->modify(self::EXPIRATION),
            $createdAt
        );
    }

    private function hash(string $plainToken): string
    {
        return hash('sha256', $plainToken);
    }
}
