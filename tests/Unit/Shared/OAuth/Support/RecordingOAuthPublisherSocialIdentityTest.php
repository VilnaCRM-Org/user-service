<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\OAuth\Support;

use App\OAuth\Infrastructure\Publisher\OAuthPublisherInterface;
use App\Tests\Shared\OAuth\Support\RecordingOAuthPublisher;
use App\Tests\Unit\UnitTestCase;
use PHPUnit\Framework\MockObject\MockObject;

final class RecordingOAuthPublisherSocialIdentityTest extends UnitTestCase
{
    private OAuthPublisherInterface&MockObject $inner;
    private RecordingOAuthPublisher $publisher;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->inner = $this->createMock(OAuthPublisherInterface::class);
        $this->publisher = new RecordingOAuthPublisher($this->inner);
    }

    public function testLinkedIsRecordedAndDelegated(): void
    {
        $userId = $this->faker->uuid();
        $sessionId = $this->faker->uuid();
        $this->expectDelegation('publishSocialIdentityLinked', $userId, 'github', $sessionId);

        $this->publisher->publishSocialIdentityLinked($userId, 'github', $sessionId);

        $this->assertSame(
            [$this->recorded($userId, 'github', $sessionId)],
            $this->publisher->linkedEvents()
        );
    }

    public function testUnlinkedIsRecordedAndDelegated(): void
    {
        $userId = $this->faker->uuid();
        $sessionId = $this->faker->uuid();
        $this->expectDelegation('publishSocialIdentityUnlinked', $userId, 'google', $sessionId);

        $this->publisher->publishSocialIdentityUnlinked($userId, 'google', $sessionId);

        $this->assertSame(
            [$this->recorded($userId, 'google', $sessionId)],
            $this->publisher->unlinkedEvents()
        );
    }

    public function testResetClearsLinkingEvents(): void
    {
        $this->publisher->publishSocialIdentityLinked(
            $this->faker->uuid(),
            'github',
            $this->faker->uuid()
        );
        $this->publisher->publishSocialIdentityUnlinked(
            $this->faker->uuid(),
            'github',
            $this->faker->uuid()
        );

        $this->publisher->reset();

        $this->assertSame([], $this->publisher->linkedEvents());
        $this->assertSame([], $this->publisher->unlinkedEvents());
    }

    private function expectDelegation(
        string $method,
        string $userId,
        string $provider,
        string $sessionId,
    ): void {
        $this->inner->expects($this->once())
            ->method($method)
            ->with($userId, $provider, $sessionId);
    }

    /**
     * @return array<string, string>
     */
    private function recorded(string $userId, string $provider, string $sessionId): array
    {
        return ['userId' => $userId, 'provider' => $provider, 'sessionId' => $sessionId];
    }
}
