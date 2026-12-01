<?php

declare(strict_types=1);

namespace App\User\Application\CommandHandler;

use App\Shared\Domain\Bus\Command\CommandHandlerInterface;
use App\User\Application\Command\CompleteTwoFactorCommand;
use App\User\Application\DTO\CompleteTwoFactorCommandResponse;
use App\User\Application\DTO\IssuedSession;
use App\User\Application\Factory\IssuedSessionFactoryInterface;
use App\User\Application\Validator\TwoFactorCodeValidatorInterface;
use App\User\Domain\Entity\PendingTwoFactor;
use App\User\Domain\Entity\User;
use App\User\Domain\Repository\PendingTwoFactorRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use App\User\Infrastructure\Publisher\TwoFactorPublisherInterface;
use DateTimeImmutable;
use Symfony\Component\HttpKernel\Exception\UnauthorizedHttpException;

/**
 * @psalm-api
 */
final readonly class CompleteTwoFactorCommandHandler implements CommandHandlerInterface
{
    private const RECOVERY_CODE_WARNING_THRESHOLD = 2;

    public function __construct(
        private UserRepositoryInterface $userRepository,
        private PendingTwoFactorRepositoryInterface $pendingTwoFactorRepository,
        private IssuedSessionFactoryInterface $issuedSessionFactory,
        private TwoFactorCodeValidatorInterface $twoFactorCodeVerifier,
        private TwoFactorPublisherInterface $events,
    ) {
    }

    public function __invoke(
        CompleteTwoFactorCommand $command
    ): CompleteTwoFactorCommandResponse {
        $pendingSession = $this->resolvePendingSession($command->pendingSessionId);
        $user = $this->resolveUser($pendingSession->getUserId());
        $method = $this->twoFactorCodeVerifier->verifyAndResolveMethod(
            $user,
            $command->twoFactorCode
        );

        if ($method === null) {
            $this->handleTwoFactorFailure($command, $pendingSession);
        }

        assert(is_string($method));
        $rememberMe = $pendingSession->isRememberMe();
        $this->consumePendingSessionOrFail($pendingSession->getId());
        $this->consumeRecoveryCodeIfNeeded($user, $command, $method);

        return $this->issueTokensAndComplete($user, $command, $rememberMe, $method);
    }

    private function issueTokensAndComplete(
        User $user,
        CompleteTwoFactorCommand $command,
        bool $rememberMe,
        string $method
    ): CompleteTwoFactorCommandResponse {
        $issued = $this->issueSession(
            $user,
            $command->ipAddress,
            $command->userAgent,
            $rememberMe
        );
        $remaining = $this->resolveRemainingCodes($user, $method);

        $this->publishEvents($user, $issued, $command, $method, $remaining);

        return $this->buildResponse($issued, $rememberMe, $remaining);
    }

    private function issueSession(
        User $user,
        string $ipAddress,
        string $userAgent,
        bool $rememberMe
    ): IssuedSession {
        return $this->issuedSessionFactory->create(
            $user,
            $ipAddress,
            $userAgent,
            $rememberMe,
            new DateTimeImmutable()
        );
    }

    /**
     * @psalm-return int<0, max>|null
     */
    private function resolveRemainingCodes(User $user, string $method): ?int
    {
        if ($method !== TwoFactorCodeValidatorInterface::METHOD_RECOVERY_CODE) {
            return null;
        }

        return $this->twoFactorCodeVerifier->countRemainingCodes($user->getId());
    }

    private function publishEvents(
        User $user,
        IssuedSession $issued,
        CompleteTwoFactorCommand $command,
        string $method,
        ?int $remaining
    ): void {
        if ($remaining !== null) {
            $this->events->publishRecoveryCodeUsed($user->getId(), $remaining);
        }

        $this->events->publishCompleted(
            $user->getId(),
            $user->getEmail(),
            $issued->sessionId,
            $command->ipAddress,
            $command->userAgent,
            $method
        );
    }

    private function buildResponse(
        IssuedSession $issued,
        bool $rememberMe,
        ?int $remainingCodes
    ): CompleteTwoFactorCommandResponse {
        $warningMessage = $this->buildWarningMessage($remainingCodes);
        $codesForResponse = $warningMessage !== null ? $remainingCodes : null;
        $response = new CompleteTwoFactorCommandResponse(
            $issued->accessToken,
            $issued->refreshToken,
            $codesForResponse,
            $warningMessage
        );

        if ($rememberMe) {
            return $response->withRememberMe();
        }

        return $response;
    }

    private function buildWarningMessage(?int $remainingCodes): ?string
    {
        if ($remainingCodes === null || $remainingCodes > self::RECOVERY_CODE_WARNING_THRESHOLD) {
            return null;
        }

        if ($remainingCodes === 0) {
            return 'All recovery codes have been used. Regenerate immediately.';
        }

        return sprintf('Only %d recovery code(s) remaining. Regenerate soon.', $remainingCodes);
    }

    private function consumeRecoveryCodeIfNeeded(
        User $user,
        CompleteTwoFactorCommand $command,
        string $method
    ): void {
        if ($method !== TwoFactorCodeValidatorInterface::METHOD_RECOVERY_CODE) {
            return;
        }

        try {
            $this->twoFactorCodeVerifier->consumeRecoveryCodeOrFail(
                $user,
                $command->twoFactorCode
            );
        } catch (UnauthorizedHttpException) {
            // The pending session was already consumed before this point, so the
            // brute-force counter is no longer applicable here.
            $this->failWithoutCountingAttempt($command);
        }
    }

    private function resolvePendingSession(string $pendingSessionId): PendingTwoFactor
    {
        $pendingSession = $this->pendingTwoFactorRepository->findById($pendingSessionId);
        if (
            !$pendingSession instanceof PendingTwoFactor
            || $pendingSession->isExpired()
            || $pendingSession->hasExhaustedAttempts()
        ) {
            throw new UnauthorizedHttpException(
                'Bearer',
                User::TWO_FACTOR_SESSION_EXPIRED_MESSAGE
            );
        }

        return $pendingSession;
    }

    private function resolveUser(string $userId): User
    {
        $user = $this->userRepository->findById($userId);
        if (!$user instanceof User || !$user->isTwoFactorEnabled()) {
            throw new UnauthorizedHttpException(
                'Bearer',
                User::TWO_FACTOR_SESSION_EXPIRED_MESSAGE
            );
        }

        return $user;
    }

    private function consumePendingSessionOrFail(string $pendingSessionId): void
    {
        if (
            $this->pendingTwoFactorRepository->consumeIfActive(
                $pendingSessionId,
                new DateTimeImmutable()
            )
        ) {
            return;
        }

        throw new UnauthorizedHttpException(
            'Bearer',
            User::TWO_FACTOR_SESSION_EXPIRED_MESSAGE
        );
    }

    private function handleTwoFactorFailure(
        CompleteTwoFactorCommand $command,
        PendingTwoFactor $pendingSession
    ): never {
        $this->registerFailedAttempt($pendingSession);
        $this->publishFailureAndThrow($command);
    }

    private function failWithoutCountingAttempt(CompleteTwoFactorCommand $command): never
    {
        $this->publishFailureAndThrow($command);
    }

    private function publishFailureAndThrow(CompleteTwoFactorCommand $command): never
    {
        $this->events->publishFailed(
            $command->pendingSessionId,
            $command->ipAddress,
            'invalid_code'
        );

        throw new UnauthorizedHttpException(
            'Bearer',
            User::TWO_FACTOR_CODE_INVALID_MESSAGE
        );
    }

    private function registerFailedAttempt(PendingTwoFactor $pendingSession): void
    {
        $pendingSession->recordFailedAttempt();

        if ($pendingSession->hasExhaustedAttempts()) {
            $this->pendingTwoFactorRepository->delete($pendingSession);

            return;
        }

        $this->pendingTwoFactorRepository->save($pendingSession);
    }
}
