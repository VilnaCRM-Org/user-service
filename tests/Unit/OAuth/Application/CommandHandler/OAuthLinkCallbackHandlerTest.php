<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\CommandHandler;

use App\OAuth\Application\Collection\OAuthProviderCollection;
use App\OAuth\Application\Command\HandleOAuthCallbackCommand;
use App\OAuth\Application\CommandHandler\OAuthLinkCallbackHandler;
use App\OAuth\Application\Provider\OAuthProviderInterface;
use App\OAuth\Application\Provider\OAuthProviderRegistry;
use App\OAuth\Application\Service\SocialIdentityLinker;
use App\OAuth\Domain\Entity\SocialIdentity;
use App\OAuth\Domain\Entity\UnlinkedSocialIdentity;
use App\OAuth\Domain\Exception\OAuthEmailUnavailableException;
use App\OAuth\Domain\Exception\OAuthProviderException;
use App\OAuth\Domain\Exception\UnverifiedProviderEmailException;
use App\OAuth\Domain\Repository\SocialIdentityRepositoryInterface;
use App\OAuth\Domain\Repository\UnlinkedSocialIdentityRepositoryInterface;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use App\OAuth\Domain\ValueObject\OAuthStatePayload;
use App\OAuth\Domain\ValueObject\OAuthUserProfile;
use App\OAuth\Infrastructure\Publisher\OAuthPublisherInterface;
use App\Shared\Infrastructure\Factory\UuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Factory\IdFactoryInterface;
use App\User\Domain\Entity\AuthSession;
use App\User\Domain\Entity\User;
use App\User\Domain\Repository\AuthSessionRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use DateTimeImmutable;
use PHPUnit\Framework\MockObject\MockObject;

final class OAuthLinkCallbackHandlerTest extends UnitTestCase
{
    private OAuthProviderInterface&MockObject $oAuthProvider;
    private SocialIdentityRepositoryInterface&MockObject $identities;
    private UnlinkedSocialIdentityRepositoryInterface&MockObject $unlinked;
    private UserRepositoryInterface&MockObject $users;
    private OAuthPublisherInterface&MockObject $publisher;
    private AuthSessionRepositoryInterface&MockObject $sessions;
    private string $userId;
    private OAuthProvider $provider;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->provider = OAuthProvider::fromString('github');
        $this->userId = $this->faker->uuid();
        $this->oAuthProvider = $this->createMock(OAuthProviderInterface::class);
        $this->oAuthProvider->method('getProvider')->willReturn($this->provider);
        $this->identities = $this->createMock(SocialIdentityRepositoryInterface::class);
        $this->unlinked = $this->createMock(
            UnlinkedSocialIdentityRepositoryInterface::class
        );
        $this->users = $this->createMock(UserRepositoryInterface::class);
        $this->publisher = $this->createMock(OAuthPublisherInterface::class);
        $this->users->method('findById')->willReturn($this->createUser());
        $this->sessions = $this->createMock(AuthSessionRepositoryInterface::class);
        $this->sessions->method('findById')->willReturn($this->createSession($this->userId));
    }

    public function testLinksTheProviderAccountToTheRecordedUser(): void
    {
        $this->arrangeProfile('gh-42');
        $this->identities->method('findByProviderAndProviderId')->willReturn(null);
        $this->identities->method('findByUserIdAndProvider')->willReturn(null);
        $this->identities->expects($this->once())
            ->method('save')
            ->with($this->callback($this->isIdentityOfRecordedUser('gh-42')));
        $this->publisher->expects($this->once())
            ->method('publishSocialIdentityLinked')
            ->with($this->userId, 'github', 'session-id');

        $command = $this->createCommand();
        $this->createHandler()->handle($this->userId, $this->createPayload(), $command);

        $response = $command->getResponse();
        $this->assertTrue($response->isLinkFlow());
        $this->assertSame('linked', $response->getLinkResult());
        $this->assertFalse($response->isTwoFactorEnabled());
        $this->assertNull($response->getAccessToken());
        $this->assertNull($response->getRefreshToken());
        $this->assertNull($response->getPendingSessionId());
    }

    public function testLinkingForgetsAnEarlierExplicitUnlink(): void
    {
        $tombstone = new UnlinkedSocialIdentity(
            $this->faker->uuid(),
            $this->provider,
            'gh-42',
            $this->userId,
            new DateTimeImmutable(),
        );
        $this->arrangeProfile('gh-42');
        $this->identities->method('findByProviderAndProviderId')->willReturn(null);
        $this->identities->method('findByUserIdAndProvider')->willReturn(null);
        $this->unlinked->expects($this->once())
            ->method('findByUserAndProviderAccount')
            ->with($this->userId, $this->provider, 'gh-42')
            ->willReturn($tombstone);
        $this->unlinked->expects($this->never())->method('delete');
        $this->identities->expects($this->never())->method('save');
        $this->identities->expects($this->once())
            ->method('saveAndForgetUnlink')
            ->with($this->anything(), $this->identicalTo($tombstone));

        $command = $this->createCommand();
        $this->createHandler()->handle($this->userId, $this->createPayload(), $command);

        $this->assertSame('linked', $command->getResponse()->getLinkResult());
    }

    public function testNoTombstoneMeansNothingIsDeleted(): void
    {
        $this->arrangeProfile('gh-42');
        $this->identities->method('findByProviderAndProviderId')->willReturn(null);
        $this->identities->method('findByUserIdAndProvider')->willReturn(null);
        $this->unlinked->method('findByUserAndProviderAccount')->willReturn(null);
        $this->unlinked->expects($this->never())->method('delete');
        $this->identities->expects($this->never())->method('saveAndForgetUnlink');

        $this->createHandler()->handle(
            $this->userId,
            $this->createPayload(),
            $this->createCommand()
        );
    }

    public function testRefusesAProviderAccountLinkedToAnotherUser(): void
    {
        $this->arrangeProfile('gh-42');
        $this->identities->method('findByProviderAndProviderId')
            ->willReturn($this->createIdentity($this->faker->uuid()));
        $this->expectNothingLinked();

        $command = $this->createCommand();
        $this->createHandler()->handle($this->userId, $this->createPayload(), $command);

        $this->assertSame(
            'provider_account_already_linked',
            $command->getResponse()->getLinkResult()
        );
    }

    public function testRefusesAProviderAccountAlreadyLinkedToTheSameUser(): void
    {
        $this->arrangeProfile('gh-42');
        $this->identities->method('findByProviderAndProviderId')
            ->willReturn($this->createIdentity($this->userId));
        $this->expectNothingLinked();

        $command = $this->createCommand();
        $this->createHandler()->handle($this->userId, $this->createPayload(), $command);

        $this->assertSame(
            'provider_already_linked',
            $command->getResponse()->getLinkResult()
        );
    }

    public function testRefusesWhenTheUserAlreadyHasAnotherAccountOfTheProvider(): void
    {
        $this->arrangeProfile('gh-42');
        $this->identities->method('findByProviderAndProviderId')->willReturn(null);
        $this->identities->method('findByUserIdAndProvider')
            ->with($this->userId, $this->provider)
            ->willReturn($this->createIdentity($this->userId));
        $this->expectNothingLinked();

        $command = $this->createCommand();
        $this->createHandler()->handle($this->userId, $this->createPayload(), $command);

        $this->assertSame(
            'provider_already_linked',
            $command->getResponse()->getLinkResult()
        );
    }

    public function testReportsProviderFailureAsResultCode(): void
    {
        $this->oAuthProvider->method('supportsPkce')->willReturn(true);
        $this->oAuthProvider->method('exchangeCode')
            ->willThrowException(new OAuthProviderException('github', 'boom'));
        $this->expectNothingLinked();

        $command = $this->createCommand();
        $this->createHandler()->handle($this->userId, $this->createPayload(), $command);

        $this->assertSame('provider_unavailable', $command->getResponse()->getLinkResult());
    }

    public function testReportsMissingProviderEmailAsResultCode(): void
    {
        $this->assertProfileFailureReportedAs(
            new OAuthEmailUnavailableException('github'),
            'provider_email_unavailable'
        );
    }

    public function testReportsUnverifiedProviderEmailAsResultCode(): void
    {
        $this->assertProfileFailureReportedAs(
            new UnverifiedProviderEmailException('github'),
            'unverified_provider_email'
        );
    }

    public function testReportsAVanishedLinkingUserAsAnEndedLinkSession(): void
    {
        $users = $this->createMock(UserRepositoryInterface::class);
        $users->method('findById')->willReturn(null);
        $this->arrangeProfile('gh-42');
        $this->expectNothingLinked();

        $command = $this->createCommand();

        $this->createHandler($users)->handle($this->userId, $this->createPayload(), $command);

        $this->assertSame('link_session_ended', $command->getResponse()->getLinkResult());
    }

    public function testPassesThePkceVerifierOnlyToProvidersThatSupportIt(): void
    {
        $this->oAuthProvider->method('supportsPkce')->willReturn(false);
        $this->oAuthProvider->expects($this->once())
            ->method('exchangeCode')
            ->with('provider-code', null)
            ->willReturn('token');
        $this->oAuthProvider->method('fetchProfile')
            ->willReturn(new OAuthUserProfile('a@b.test', 'Name', 'gh-42', true));
        $this->identities->method('findByProviderAndProviderId')->willReturn(null);
        $this->identities->method('findByUserIdAndProvider')->willReturn(null);

        $this->createHandler()->handle(
            $this->userId,
            $this->createPayload(),
            $this->createCommand()
        );
    }

    public function testPassesThePkceVerifierToProvidersThatSupportIt(): void
    {
        $this->oAuthProvider->method('supportsPkce')->willReturn(true);
        $this->oAuthProvider->expects($this->once())
            ->method('exchangeCode')
            ->with('provider-code', 'verifier')
            ->willReturn('token');
        $this->oAuthProvider->method('fetchProfile')
            ->willReturn(new OAuthUserProfile('a@b.test', 'Name', 'gh-42', true));
        $this->identities->method('findByProviderAndProviderId')->willReturn(null);
        $this->identities->method('findByUserIdAndProvider')->willReturn(null);

        $this->createHandler()->handle(
            $this->userId,
            $this->createPayload(),
            $this->createCommand()
        );
    }

    private function isIdentityOfRecordedUser(string $providerId): \Closure
    {
        return fn (SocialIdentity $identity): bool => $identity->getUserId() === $this->userId
            && $identity->getProviderId() === $providerId
            && (string) $identity->getProvider() === 'github';
    }

    private function expectNothingLinked(): void
    {
        $this->identities->expects($this->never())->method('save');
        $this->publisher->expects($this->never())->method('publishSocialIdentityLinked');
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

    private function arrangeProfile(string $providerId): void
    {
        $this->oAuthProvider->method('supportsPkce')->willReturn(true);
        $this->oAuthProvider->method('exchangeCode')->willReturn('token');
        $this->oAuthProvider->method('fetchProfile')->willReturn(
            new OAuthUserProfile($this->faker->safeEmail(), 'Name', $providerId, true)
        );
    }

    private function createCommand(): HandleOAuthCallbackCommand
    {
        return new HandleOAuthCallbackCommand(
            'github',
            'provider-code',
            'state',
            'binding',
            '127.0.0.1',
            'agent',
        );
    }

    private function createPayload(?string $sessionId = 'session-id'): OAuthStatePayload
    {
        return new OAuthStatePayload(
            'github',
            'verifier',
            hash('sha256', 'binding'),
            'https://api.example.test/callback',
            new DateTimeImmutable(),
            $this->userId,
            $sessionId,
        );
    }

    private function createIdentity(string $ownerId): SocialIdentity
    {
        return new SocialIdentity(
            $this->faker->uuid(),
            $this->provider,
            'gh-42',
            $ownerId,
            new DateTimeImmutable(),
        );
    }

    private function createUser(): User
    {
        return new User(
            $this->faker->safeEmail(),
            $this->faker->lexify('??'),
            $this->faker->sha256(),
            (new UuidTransformer(new UuidFactory()))->transformFromString($this->userId),
        );
    }

    private function createHandler(
        ?UserRepositoryInterface $users = null,
    ): OAuthLinkCallbackHandler {
        $idFactory = $this->createMock(IdFactoryInterface::class);
        $idFactory->method('create')->willReturn($this->faker->uuid());

        return new OAuthLinkCallbackHandler(
            new OAuthProviderRegistry(new OAuthProviderCollection($this->oAuthProvider)),
            new SocialIdentityLinker(
                $this->identities,
                $idFactory,
                $this->unlinked,
                $users ?? $this->users,
            ),
            $this->publisher,
            $this->sessions,
        );
    }

    private function assertProfileFailureReportedAs(
        \Throwable $failure,
        string $expectedResult
    ): void {
        $this->oAuthProvider->method('supportsPkce')->willReturn(true);
        $this->oAuthProvider->method('exchangeCode')->willReturn('token');
        $this->oAuthProvider->method('fetchProfile')->willThrowException($failure);
        $this->expectNothingLinked();

        $command = $this->createCommand();
        $this->createHandler()->handle($this->userId, $this->createPayload(), $command);

        $this->assertSame($expectedResult, $command->getResponse()->getLinkResult());
    }
}
