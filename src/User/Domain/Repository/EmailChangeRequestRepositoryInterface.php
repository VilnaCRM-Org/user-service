<?php

declare(strict_types=1);

namespace App\User\Domain\Repository;

use App\User\Domain\Entity\EmailChangeRequest;

interface EmailChangeRequestRepositoryInterface
{
    public function save(EmailChangeRequest $request): void;

    /**
     * Atomically removes and returns the request of a confirmation token, so a
     * token can be used once even under concurrent calls.
     */
    public function consumeByConfirmationToken(string $plainToken): ?EmailChangeRequest;

    /**
     * Atomically removes and returns the request of a cancellation token.
     */
    public function consumeByCancellationToken(string $plainToken): ?EmailChangeRequest;

    public function findByUserId(string $userId): ?EmailChangeRequest;

    public function deleteByUserId(string $userId): void;
}
