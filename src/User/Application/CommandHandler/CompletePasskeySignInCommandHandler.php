<?php

declare(strict_types=1);

namespace App\User\Application\CommandHandler;

use App\Shared\Domain\Bus\Command\CommandHandlerInterface;
use App\User\Application\Command\CompletePasskeySignInCommand;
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
        $storedCredential = $this->resolveStoredCredential($command->credential, $userId);
        $user = $this->userResolver->resolveCredentialOwner($storedCredential->getUserId());
        $now = $this->verifyAndMarkUsed($command, $challenge, $user, $storedCredential);
        $rememberMe = $challenge->isRememberMe();
        $this->challengeResolver->deleteBestEffort($challenge, self::CLEANUP_FAILURE_MESSAGE);

        if ($user->isTwoFactorEnabled()) {
            $command->setResponse($this->twoFactorHandler->handle($user, $rememberMe, $now));

            return;
        }

        $command->setResponse($this->authenticationIssuer->issue(
            $user,
            $rememberMe,
            $command->ipAddress,
            $command->userAgent,
            $now
        ));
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
        User $user,
        PasskeyCredential $storedCredential
    ): DateTimeImmutable {
        try {
            return $this->verifyAndRecordUsage($challenge, $command->credential, $storedCredential);
        } catch (UnauthorizedHttpException $exception) {
            $this->authenticationIssuer->publishFailure(
                $user,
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
