<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\CommandHandler;

use App\OAuth\Application\Collection\OAuthProviderCollection;
use App\OAuth\Application\Command\HandleOAuthCallbackCommand;
use App\OAuth\Application\CommandHandler\OAuthLinkCallbackHandler;
use App\OAuth\Application\Provider\OAuthProviderInterface;
use App\OAuth\Application\Provider\OAuthProviderRegistry;
use App\OAuth\Application\Service\SocialIdentityLinker;
use App\OAuth\Domain\Repository\SocialIdentityRepositoryInterface;
use App\OAuth\Domain\Repository\UnlinkedSocialIdentityRepositoryInterface;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use App\OAuth\Domain\ValueObject\OAuthStatePayload;
use App\OAuth\Domain\ValueObject\OAuthUserProfile;
use App\OAuth\Infrastructure\Publisher\OAuthPublisherInterface;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Factory\IdFactoryInterface;
use App\User\Domain\Entity\AuthSession;
use App\User\Domain\Repository\AuthSessionRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use DateTimeImmutable;
use PHPUnit\Framework\MockObject\MockObject;

/**
 * The refusals of the link callback that do not depend on the provider account:
 * the starting session must be alive and the provider must vouch for the e-mail.
 */
final class OAuthLinkCallbackHandlerGuardsTest extends UnitTestCase
{
    private OAuthProviderInterface&MockObject $oAuthProvider;
    private SocialIdentityRepositoryInterface&MockObject $identities;
    private OAuthPublisherInterface&MockObject $publisher;
    private AuthSessionRepositoryInterface&MockObject $sessions;
    private string $userId;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->userId = $this->faker->uuid();
        $this->oAuthProvider = $this->createMock(OAuthProviderInterface::class);
        $this->oAuthProvider->method('getProvider')
            ->willReturn(OAuthProvider::fromString('github'));
        $this->oAuthProvider->method('supportsPkce')->willReturn(true);
        $this->oAuthProvider->method('exchangeCode')->willReturn('token');
        $this->identities = $this->createMock(SocialIdentityRepositoryInterface::class);
        $this->identities->expects($this->never())->method('save');
        $this->publisher = $this->createMock(OAuthPublisherInterface::class);
        $this->publisher->expects($this->never())->method('publishSocialIdentityLinked');
        $this->sessions = $this->createMock(AuthSessionRepositoryInterface::class);
    }

    public function testRefusesAnUnverifiedProviderProfile(): void
    {
        $this->sessions->method('findById')->willReturn($this->createSession($this->userId));
        $this->oAuthProvider->method('fetchProfile')->willReturn(
            new OAuthUserProfile($this->faker->safeEmail(), 'Name', 'gh-42', false)
        );

        $this->assertSame('unverified_provider_email', $this->handle('session-id'));
    }

    public function testRefusesWhenTheStartingSessionWasSignedOut(): void
    {
        $session = $this->createSession($this->userId);
        $session->revoke();
        $this->sessions->method('findById')->willReturn($session);
        $this->oAuthProvider->expects($this->never())->method('exchangeCode');

        $this->assertSame('link_session_ended', $this->handle('session-id'));
    }

    public function testRefusesWhenTheStartingSessionNoLongerExists(): void
    {
        $this->sessions->method('findById')->willReturn(null);

        $this->assertSame('link_session_ended', $this->handle('session-id'));
    }

    public function testRefusesWhenTheStateCarriesNoSession(): void
    {
        $this->sessions->expects($this->never())->method('findById');

        $this->assertSame('link_session_ended', $this->handle(null));
    }

    public function testRefusesAnExpiredStartingSession(): void
    {
        $this->sessions->method('findById')->willReturn(new AuthSession(
            'session-id',
            $this->userId,
            '127.0.0.1',
            'agent',
            new DateTimeImmutable('-2 days'),
            new DateTimeImmutable('-1 day'),
            false,
        ));

        $this->assertSame('link_session_ended', $this->handle('session-id'));
    }

    public function testRefusesASessionOfAnotherUser(): void
    {
        $this->sessions->method('findById')
            ->willReturn($this->createSession($this->faker->uuid()));

        $this->assertSame('link_session_ended', $this->handle('session-id'));
    }

    private function handle(?string $sessionId): ?string
    {
        $command = new HandleOAuthCallbackCommand(
            'github',
            'provider-code',
            'state',
            'binding',
            '127.0.0.1',
            'agent',
        );
        $payload = new OAuthStatePayload(
            'github',
            'verifier',
            hash('sha256', 'binding'),
            'https://api.example.test/callback',
            new DateTimeImmutable(),
            $this->userId,
            $sessionId,
        );

        $this->createHandler()->handle($this->userId, $payload, $command);

        return $command->getResponse()->getLinkResult();
    }

    private function createSession(string $ownerId): AuthSession
    {
        return new AuthSession(
            'session-id',
            $ownerId,
            '127.0.0.1',
            'agent',
            new DateTimeImmutable(),
            new DateTimeImmutable('+1 day'),
            false,
        );
    }

    private function createHandler(): OAuthLinkCallbackHandler
    {
        return new OAuthLinkCallbackHandler(
            new OAuthProviderRegistry(new OAuthProviderCollection($this->oAuthProvider)),
            new SocialIdentityLinker(
                $this->identities,
                $this->createMock(IdFactoryInterface::class),
                $this->createMock(UnlinkedSocialIdentityRepositoryInterface::class),
                $this->createMock(UserRepositoryInterface::class),
            ),
            $this->publisher,
            $this->sessions,
        );
    }
}
