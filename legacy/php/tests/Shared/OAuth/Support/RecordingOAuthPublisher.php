<?php

declare(strict_types=1);

namespace App\Tests\Shared\OAuth\Support;

use App\OAuth\Infrastructure\Publisher\OAuthPublisherInterface;

final class RecordingOAuthPublisher implements OAuthPublisherInterface
{
    /** @var list<array{userId: string, email: string, provider: string}> */
    private array $createdEvents = [];

    /** @var list<array{userId: string, email: string, provider: string, sessionId: string}> */
    private array $signedInEvents = [];

    /** @var list<array{userId: string, provider: string, sessionId: string}> */
    private array $linkedEvents = [];

    /** @var list<array{userId: string, provider: string, sessionId: string}> */
    private array $unlinkedEvents = [];

    public function __construct(private readonly OAuthPublisherInterface $inner)
    {
    }

    #[\Override]
    public function publishUserCreated(
        string $userId,
        string $email,
        string $provider,
    ): void {
        $this->createdEvents[] = [
            'userId' => $userId,
            'email' => $email,
            'provider' => $provider,
        ];

        $this->inner->publishUserCreated($userId, $email, $provider);
    }

    #[\Override]
    public function publishUserSignedIn(
        string $userId,
        string $email,
        string $provider,
        string $sessionId,
    ): void {
        $this->signedInEvents[] = [
            'userId' => $userId,
            'email' => $email,
            'provider' => $provider,
            'sessionId' => $sessionId,
        ];

        $this->inner->publishUserSignedIn(
            $userId,
            $email,
            $provider,
            $sessionId,
        );
    }

    #[\Override]
    public function publishSocialIdentityLinked(
        string $userId,
        string $provider,
        string $sessionId,
    ): void {
        $this->linkedEvents[] = [
            'userId' => $userId,
            'provider' => $provider,
            'sessionId' => $sessionId,
        ];

        $this->inner->publishSocialIdentityLinked($userId, $provider, $sessionId);
    }

    #[\Override]
    public function publishSocialIdentityUnlinked(
        string $userId,
        string $provider,
        string $sessionId,
    ): void {
        $this->unlinkedEvents[] = [
            'userId' => $userId,
            'provider' => $provider,
            'sessionId' => $sessionId,
        ];

        $this->inner->publishSocialIdentityUnlinked($userId, $provider, $sessionId);
    }

    /**
     * @return list<array{userId: string, provider: string, sessionId: string}>
     */
    public function linkedEvents(): array
    {
        return $this->linkedEvents;
    }

    /**
     * @return list<array{userId: string, provider: string, sessionId: string}>
     */
    public function unlinkedEvents(): array
    {
        return $this->unlinkedEvents;
    }

    /**
     * @return list<array{userId: string, email: string, provider: string}>
     */
    public function createdEvents(): array
    {
        return $this->createdEvents;
    }

    /**
     * @return list<array{userId: string, email: string, provider: string, sessionId: string}>
     */
    public function signedInEvents(): array
    {
        return $this->signedInEvents;
    }

    public function reset(): void
    {
        $this->createdEvents = [];
        $this->signedInEvents = [];
        $this->linkedEvents = [];
        $this->unlinkedEvents = [];
    }
}
