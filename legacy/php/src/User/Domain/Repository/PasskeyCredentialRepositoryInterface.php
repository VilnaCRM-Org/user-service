<?php

declare(strict_types=1);

namespace App\User\Domain\Repository;

use App\User\Domain\Collection\PasskeyCredentialCollection;
use App\User\Domain\Entity\PasskeyCredential;

interface PasskeyCredentialRepositoryInterface
{
    public function save(PasskeyCredential $credential): void;

    /**
     * Persists the record and last-used time only when the stored record still
     * equals $expectedCredentialRecord; returns false when another request
     * already advanced the credential, so the signature counter never rolls back.
     */
    public function recordUsage(
        PasskeyCredential $credential,
        string $expectedCredentialRecord
    ): bool;

    public function delete(PasskeyCredential $credential): void;

    /**
     * Removes every credential of the user, e.g. when a password reset must
     * invalidate passkeys that could have been enrolled by a third party.
     */
    public function deleteByUserId(string $userId): void;

    public function findByCredentialId(string $credentialId): ?PasskeyCredential;

    public function findByUserId(string $userId): PasskeyCredentialCollection;

    public function existsByCredentialId(string $credentialId): bool;
}
