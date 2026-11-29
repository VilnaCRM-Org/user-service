<?php

declare(strict_types=1);

namespace App\User\Application\CommandHandler;

use App\Shared\Domain\Bus\Command\CommandHandlerInterface;
use App\User\Application\Command\CompletePasskeySignInCommand;
use App\User\Application\DTO\PasskeyAuthenticationResult;
use App\User\Application\Resolver\PasskeyChallengeResolver;
use App\User\Application\Resolver\PasskeyCredentialResolver;
use App\User\Application\Resolver\PasskeyUserResolver;
use App\User\Application\Service\PasskeyAuthenticationIssuer;
use App\User\Application\Service\PasskeyTwoFactorHandler;
use App\User\Application\Validator\PasskeyCredentialValidatorInterface;
use App\User\Domain\Entity\PasskeyChallenge;
use App\User\Domain\Entity\PasskeyCredential;
use App\User\Domain\Entity\User;
use App\User\Domain\Repository\PasskeyCredentialRepositoryInterface;
use DateTimeImmutable;
use Symfony\Component\HttpKernel\Exception\UnauthorizedHttpException;

final readonly class CompletePasskeySignInCommandHandler implements CommandHandlerInterface
{
    private const FAILURE_REASON = 'invalid_passkey';
    private const CLEANUP_FAILURE_MESSAGE = 'Passkey sign-in challenge cleanup failed.';

    public function __construct(
        private PasskeyChallengeResolver $challengeResolver,
        private PasskeyCredentialResolver $credentialResolver,
        private PasskeyUserResolver $userResolver,
        private PasskeyCredentialValidatorInterface $credentialValidator,
        private PasskeyCredentialRepositoryInterface $credentialRepository,
        private PasskeyTwoFactorHandler $twoFactorHandler,
        private PasskeyAuthenticationIssuer $authenticationIssuer
    ) {
    }

    public function __invoke(CompletePasskeySignInCommand $command): void
    {
        $challenge = $this->challengeResolver->resolveAuthentication($command->challengeId);
        $userId = $challenge->getUserId();
        [$storedCredential, $user] = $this->resolveCredentialAndOwner(
            $command,
            $userId,
            $challenge->getEmail()
        );
        $now = $this->verifyAndMarkUsed($command, $challenge, $user->getEmail(), $storedCredential);
        $this->challengeResolver->deleteBestEffort($challenge, self::CLEANUP_FAILURE_MESSAGE);
        $command->setResponse($this->issueAuthentication($command, $user, $challenge, $now));
    }

    private function issueAuthentication(
        CompletePasskeySignInCommand $command,
        User $user,
        PasskeyChallenge $challenge,
        DateTimeImmutable $now
    ): PasskeyAuthenticationResult {
        $rememberMe = $challenge->isRememberMe();

        if ($user->isTwoFactorEnabled()) {
            return $this->twoFactorHandler->handle($user, $rememberMe, $now);
        }

        return $this->authenticationIssuer->issue(
            $user,
            $rememberMe,
            $command->ipAddress,
            $command->userAgent,
            $now
        );
    }

    /**
     * @return array{PasskeyCredential, User}
     */
    private function resolveCredentialAndOwner(
        CompletePasskeySignInCommand $command,
        ?string $userId,
        ?string $challengeEmail
    ): array {
        try {
            $storedCredential = $this->resolveStoredCredential($command->credential, $userId);

            return [
                $storedCredential,
                $this->userResolver->resolveCredentialOwner($storedCredential->getUserId()),
            ];
        } catch (UnauthorizedHttpException $exception) {
            $this->authenticationIssuer->publishFailure(
                $challengeEmail ?? '',
                $command->ipAddress,
                $command->userAgent,
                self::FAILURE_REASON
            );

            throw $exception;
        }
    }

    /**
     * @param array<string, scalar|array|null> $credential
     */
    private function resolveStoredCredential(array $credential, ?string $userId): PasskeyCredential
    {
        $credentialId = $this->credentialValidator->extractCredentialId($credential);

        return $this->credentialResolver->resolveForOptionalUser($credentialId, $userId);
    }

    private function verifyAndMarkUsed(
        CompletePasskeySignInCommand $command,
        PasskeyChallenge $challenge,
        string $email,
        PasskeyCredential $storedCredential
    ): DateTimeImmutable {
        try {
            return $this->verifyAndRecordUsage($challenge, $command->credential, $storedCredential);
        } catch (UnauthorizedHttpException $exception) {
            $this->authenticationIssuer->publishFailure(
                $email,
                $command->ipAddress,
                $command->userAgent,
                self::FAILURE_REASON
            );

            throw $exception;
        }
    }

    /**
     * @param array<string, scalar|array|null> $credential
     */
    private function verifyAndRecordUsage(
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
