<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\CommandHandler;

use App\OAuth\Application\Collection\OAuthProviderCollection;
use App\OAuth\Application\Command\InitiateOAuthCommand;
use App\OAuth\Application\CommandHandler\InitiateOAuthCommandHandler;
use App\OAuth\Application\Provider\OAuthProviderInterface;
use App\OAuth\Application\Provider\OAuthProviderRegistry;
use App\OAuth\Domain\Repository\OAuthStateRepositoryInterface;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use App\OAuth\Domain\ValueObject\OAuthStatePayload;
use App\Tests\Unit\UnitTestCase;
use PHPUnit\Framework\MockObject\MockObject;

final class InitiateOAuthCommandHandlerLinkTest extends UnitTestCase
{
    private OAuthStateRepositoryInterface&MockObject $stateRepository;
    private InitiateOAuthCommandHandler $handler;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $provider = $this->createMock(OAuthProviderInterface::class);
        $provider->method('getProvider')->willReturn(OAuthProvider::fromString('github'));
        $provider->method('supportsPkce')->willReturn(true);
        $provider->method('getAuthorizationUrl')->willReturn($this->faker->url());
        $this->stateRepository = $this->createMock(OAuthStateRepositoryInterface::class);
        $this->handler = new InitiateOAuthCommandHandler(
            new OAuthProviderRegistry(new OAuthProviderCollection($provider)),
            $this->stateRepository,
        );
    }

    public function testRecordsTheLinkingUserInTheState(): void
    {
        $userId = $this->faker->uuid();
        $this->stateRepository->expects($this->once())
            ->method('save')
            ->with(
                $this->isType('string'),
                $this->callback(
                    static fn (OAuthStatePayload $payload): bool => $payload->linkUserId === $userId
                ),
                $this->isType('int'),
            );

        $this->handler->__invoke(
            new InitiateOAuthCommand('github', $this->faker->url(), $userId)
        );
    }

    public function testRecordsTheLinkingSessionInTheState(): void
    {
        $this->stateRepository->expects($this->once())
            ->method('save')
            ->with(
                $this->isType('string'),
                $this->callback(
                    static fn (OAuthStatePayload $p): bool => $p->linkSessionId === 'session-id'
                ),
                $this->isType('int'),
            );

        $this->handler->__invoke(new InitiateOAuthCommand(
            'github',
            $this->faker->url(),
            $this->faker->uuid(),
            'session-id'
        ));
    }

    public function testSignInFlowsRecordNoUser(): void
    {
        $this->stateRepository->expects($this->once())
            ->method('save')
            ->with(
                $this->isType('string'),
                $this->callback(
                    static fn (OAuthStatePayload $payload): bool => $payload->linkUserId === null
                        && $payload->linkSessionId === null
                ),
                $this->isType('int'),
            );

        $this->handler->__invoke(new InitiateOAuthCommand('github', $this->faker->url()));
    }
}
