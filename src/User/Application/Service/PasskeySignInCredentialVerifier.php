<?php

declare(strict_types=1);

namespace App\User\Application\Service;

use App\User\Application\Resolver\PasskeyCredentialResolver;
use App\User\Application\Resolver\PasskeyUserResolver;
use App\User\Application\Validator\PasskeyAccountLockoutValidator;
use App\User\Application\Validator\PasskeyCredentialValidatorInterface;
use App\User\Domain\Entity\PasskeyChallenge;
use App\User\Domain\Entity\PasskeyCredential;
use App\User\Domain\Entity\User;
use App\User\Domain\Repository\PasskeyCredentialRepositoryInterface;
use DateTimeImmutable;
use Symfony\Component\HttpKernel\Exception\UnauthorizedHttpException;

final readonly class PasskeySignInCredentialVerifier
{
    public function __construct(
        private PasskeyCredentialResolver $credentialResolver,
        private PasskeyUserResolver $userResolver,
        private PasskeyCredentialValidatorInterface $credentialValidator,
        private PasskeyCredentialRepositoryInterface $credentialRepository,
        private PasskeyAccountLockoutValidator $lockoutValidator
    ) {
    }

    /**
     * @param array<string, scalar|array|null> $credential
     *
     * @return array{PasskeyCredential, User}
     */
    public function resolveCredentialAndOwner(array $credential, ?string $userId): array
    {
        $credentialId = $this->credentialValidator->extractCredentialId($credential);
        $storedCredential = $this->credentialResolver->resolveForOptionalUser(
            $credentialId,
            $userId
        );

        $owner = $this->userResolver->resolveCredentialOwner($storedCredential->getUserId());
        $this->lockoutValidator->assertNotLocked($owner->getEmail());

        return [$storedCredential, $owner];
    }

    /**
     * @param array<string, scalar|array|null> $credential
     */
    public function verifyAndRecordUsage(
        PasskeyChallenge $challenge,
        array $credential,
        PasskeyCredential $storedCredential
    ): DateTimeImmutable {
        $verifiedCredential = $this->credentialValidator->verifyAssertion(
            $challenge,
            $credential,
            $storedCredential
        );
        $now = new DateTimeImmutable();
        $previousCredentialRecord = $storedCredential->getCredentialRecord();
        $storedCredential->markUsed($verifiedCredential->getCredentialRecord(), $now);
        $recorded = $this->credentialRepository->recordUsage(
            $storedCredential,
            $previousCredentialRecord
        );

        if (!$recorded) {
            throw new UnauthorizedHttpException('Bearer', 'Invalid passkey credential.');
        }

        return $now;
    }
}
