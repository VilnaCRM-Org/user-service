<?php

declare(strict_types=1);

namespace App\Tests\Shared\Auth\Support;

use App\User\Infrastructure\Publisher\SignInPublisherInterface;

final class RecordingSignInPublisher implements SignInPublisherInterface
{
    /** @var list<array{userId: string, email: string, sessionId: string}> */
    private array $signedInEvents = [];

    /** @var list<array{email: string, reason: string}> */
    private array $failedEvents = [];

    public function __construct(private readonly SignInPublisherInterface $inner)
    {
    }

    #[\Override]
    public function publishSignedIn(
        string $userId,
        string $email,
        string $sessionId,
        string $ipAddress,
        string $userAgent,
        bool $twoFactorUsed
    ): void {
        $this->signedInEvents[] = [
            'userId' => $userId,
            'email' => $email,
            'sessionId' => $sessionId,
        ];

        $this->inner->publishSignedIn(
            $userId,
            $email,
            $sessionId,
            $ipAddress,
            $userAgent,
            $twoFactorUsed
        );
    }

    #[\Override]
    public function publishFailed(
        string $email,
        string $ipAddress,
        string $userAgent,
        string $reason
    ): void {
        $this->failedEvents[] = ['email' => $email, 'reason' => $reason];

        $this->inner->publishFailed($email, $ipAddress, $userAgent, $reason);
    }

    #[\Override]
    public function publishLockedOut(
        string $email,
        int $failedAttempts,
        int $lockoutDurationSeconds
    ): void {
        $this->inner->publishLockedOut($email, $failedAttempts, $lockoutDurationSeconds);
    }

    /**
     * @return list<array{userId: string, email: string, sessionId: string}>
     */
    public function signedInEvents(): array
    {
        return $this->signedInEvents;
    }

    /**
     * @return list<array{email: string, reason: string}>
     */
    public function failedEvents(): array
    {
        return $this->failedEvents;
    }
}
