<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\CommandHandler;

use App\OAuth\Application\Collection\OAuthProviderCollection;
use App\OAuth\Application\Command\HandleOAuthCallbackCommand;
use App\OAuth\Application\CommandHandler\HandleOAuthCallbackCommandHandler;
use App\OAuth\Application\CommandHandler\OAuthCallbackTwoFactorHandler;
use App\OAuth\Application\CommandHandler\OAuthLinkCallbackHandler;
use App\OAuth\Application\Provider\OAuthProviderInterface;
use App\OAuth\Application\Provider\OAuthProviderRegistry;
use App\OAuth\Application\Resolver\OAuthUserResolverInterface;
use App\OAuth\Application\Service\SocialIdentityLinker;
use App\OAuth\Domain\Repository\OAuthStateRepositoryInterface;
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
use App\User\Application\Factory\IssuedSessionFactoryInterface;
use App\User\Domain\Entity\AuthSession;
use App\User\Domain\Entity\User;
use App\User\Domain\Factory\PendingTwoFactorFactory;
use App\User\Domain\Repository\AuthSessionRepositoryInterface;
use App\User\Domain\Repository\PendingTwoFactorRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use DateTimeImmutable;

final class HandleOAuthCallbackCommandHandlerLinkFlowTest extends UnitTestCase
{
    public function testLinkStateLinksWithoutResolvingAUserOrIssuingASession(): void
    {
        $userId = $this->faker->uuid();
        $userResolver = $this->createMock(OAuthUserResolverInterface::class);
        $userResolver->expects($this->never())->method('resolve');
        $sessionFactory = $this->createMock(IssuedSessionFactoryInterface::class);
        $sessionFactory->expects($this->never())->method('create');
        $publisher = $this->createPublisherExpectingOnlyLinked($userId);

        $command = new HandleOAuthCallbackCommand(
            'github',
            'code',
            'state',
            'binding',
            '127.0.0.1',
            'agent',
        );
        $this->createHandler($userId, $userResolver, $sessionFactory, $publisher)
            ->__invoke($command);

        $this->assertSame('linked', $command->getResponse()->getLinkResult());
        $this->assertNull($command->getResponse()->getAccessToken());
    }

    private function createHandler(
        string $userId,
        OAuthUserResolverInterface $userResolver,
        IssuedSessionFactoryInterface $sessionFactory,
        OAuthPublisherInterface $publisher,
    ): HandleOAuthCallbackCommandHandler {
        $registry = new OAuthProviderRegistry(
            new OAuthProviderCollection($this->createProvider())
        );
        $idFactory = $this->createMock(IdFactoryInterface::class);
        $idFactory->method('create')->willReturn($this->faker->uuid());

        return new HandleOAuthCallbackCommandHandler(
            $registry,
            $this->createStateRepository($userId),
            $userResolver,
            $sessionFactory,
            $publisher,
            $this->createTwoFactorHandler($idFactory),
            new OAuthLinkCallbackHandler(
                $registry,
                $this->createLinker($userId, $idFactory),
                $publisher,
                $this->createSessions($userId),
            ),
        );
    }

    private function createSessions(string $userId): AuthSessionRepositoryInterface
    {
        $sessions = $this->createMock(AuthSessionRepositoryInterface::class);
        $sessions->method('findById')->willReturn(new AuthSession(
            'session-id',
            $userId,
            '127.0.0.1',
            'agent',
            new DateTimeImmutable(),
            new DateTimeImmutable('+1 day'),
            false,
        ));

        return $sessions;
    }

    private function createPublisherExpectingOnlyLinked(string $userId): OAuthPublisherInterface
    {
        $publisher = $this->createMock(OAuthPublisherInterface::class);
        $publisher->expects($this->never())->method('publishUserSignedIn');
        $publisher->expects($this->never())->method('publishUserCreated');
        $publisher->expects($this->once())
            ->method('publishSocialIdentityLinked')
            ->with($userId, 'github', 'session-id');

        return $publisher;
    }

    private function createTwoFactorHandler(
        IdFactoryInterface $idFactory,
    ): OAuthCallbackTwoFactorHandler {
        return new OAuthCallbackTwoFactorHandler(
            $this->createMock(PendingTwoFactorRepositoryInterface::class),
            new PendingTwoFactorFactory(),
            $idFactory,
        );
    }

    private function createProvider(): OAuthProviderInterface
    {
        $provider = $this->createMock(OAuthProviderInterface::class);
        $provider->method('getProvider')->willReturn(new OAuthProvider('github'));
        $provider->method('supportsPkce')->willReturn(true);
        $provider->method('exchangeCode')->willReturn('token');
        $provider->method('fetchProfile')
            ->willReturn(new OAuthUserProfile('x@y.test', 'N', 'gh-42', true));

        return $provider;
    }

    private function createStateRepository(string $userId): OAuthStateRepositoryInterface
    {
        $repository = $this->createMock(OAuthStateRepositoryInterface::class);
        $repository->expects($this->once())
            ->method('validateAndConsume')
            ->with('state', 'github', 'binding')
            ->willReturn(new OAuthStatePayload(
                'github',
                'verifier',
                hash('sha256', 'binding'),
                'https://api.example.test/callback',
                new DateTimeImmutable(),
                $userId,
                'session-id',
            ));

        return $repository;
    }

    private function createLinker(
        string $userId,
        IdFactoryInterface $idFactory,
    ): SocialIdentityLinker {
        $identities = $this->createMock(SocialIdentityRepositoryInterface::class);
        $identities->expects($this->once())->method('save');
        $users = $this->createMock(UserRepositoryInterface::class);
        $users->method('findById')->willReturn(new User(
            $this->faker->safeEmail(),
            'ab',
            $this->faker->sha256(),
            (new UuidTransformer(new UuidFactory()))->transformFromString($userId),
        ));

        return new SocialIdentityLinker(
            $identities,
            $idFactory,
            $this->createMock(UnlinkedSocialIdentityRepositoryInterface::class),
            $users,
        );
    }
}
