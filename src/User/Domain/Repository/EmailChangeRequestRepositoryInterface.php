<?php

declare(strict_types=1);

namespace App\User\Domain\Repository;

use App\User\Domain\Entity\EmailChangeRequest;

interface EmailChangeRequestRepositoryInterface
{
    public function save(EmailChangeRequest $request): void;

    public function findByConfirmationToken(string $plainToken): ?EmailChangeRequest;

    public function findByCancellationToken(string $plainToken): ?EmailChangeRequest;

    public function findByUserId(string $userId): ?EmailChangeRequest;

    public function deleteByUserId(string $userId): void;
}
