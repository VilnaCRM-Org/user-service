<?php

declare(strict_types=1);

namespace App\User\Application\Factory;

use App\User\Application\DTO\PasskeyPublicKeyOptions;
use App\User\Domain\Entity\PasskeyCredential;

interface PasskeyPublicKeyOptionsFactoryInterface
{
    /**
     * @param iterable<PasskeyCredential> $existingCredentials
     */
    public function createRegistrationOptions(
        string $email,
        string $userId,
        string $displayName,
        string $challengeBytes,
        iterable $existingCredentials
    ): PasskeyPublicKeyOptions;

    /**
     * @param iterable<PasskeyCredential> $existingCredentials
     */
    public function createAuthenticationOptions(
        string $challengeBytes,
        iterable $existingCredentials
    ): PasskeyPublicKeyOptions;
}
