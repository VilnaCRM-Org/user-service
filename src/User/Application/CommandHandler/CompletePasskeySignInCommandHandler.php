<?php

declare(strict_types=1);

namespace App\User\Application\CommandHandler;

use App\Shared\Domain\Bus\Command\CommandHandlerInterface;
use App\User\Application\Command\CompletePasskeySignInCommand;
use App\User\Application\DTO\PasskeyAuthenticationResult;
use App\User\Application\Factory\PasskeyPendingTwoFactorResultFactory;
use App\User\Application\Resolver\PasskeyChallengeResolver;
use App\User\Application\Service\PasskeyAuthenticationIssuer;
use App\User\Application\Validator\PasskeySignInValidator;
use App\User\Domain\Entity\PasskeyChallenge;
use App\User\Domain\Entity\PasskeyCredential;
use App\User\Domain\Entity\User;
use DateTimeImmutable;
use Symfony\Component\HttpKernel\Exception\UnauthorizedHttpException;

final readonly class CompletePasskeySignInCommandHandler implements CommandHandlerInterface
{
    private const FAILURE_REASON = 'invalid_passkey';
    private const CLEANUP_FAILURE_MESSAGE = 'Passkey sign-in challenge cleanup failed.';

    public function __construct(
        private PasskeyChallengeResolver $challengeResolver,
        private PasskeySignInValidator $signInValidator,
        private PasskeyPendingTwoFactorResultFactory $pendingTwoFactorFactory,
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
            return $this->pendingTwoFactorFactory->create($user, $rememberMe, $now);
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
            return $this->signInValidator->resolveCredentialAndOwner(
                $command->credential,
                $userId
            );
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

    private function verifyAndMarkUsed(
        CompletePasskeySignInCommand $command,
        PasskeyChallenge $challenge,
        string $email,
        PasskeyCredential $storedCredential
    ): DateTimeImmutable {
        try {
            return $this->signInValidator->verifyAndRecordUsage(
                $challenge,
                $command->credential,
                $storedCredential
            );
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
}
