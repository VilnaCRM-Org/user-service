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
use App\OAuth\Domain\Repository\SocialIdentityRepositoryInterface;
use App\OAuth\Domain\Repository\UnlinkedSocialIdentityRepositoryInterface;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use App\OAuth\Domain\ValueObject\OAuthStatePayload;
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
use PHPUnit\Framework\Attributes\DataProvider;

/**
 * The link is keyed by provider account id, so an account that reports no
 * e-mail (Facebook, X) or no verified e-mail (GitHub, Google) must still link:
 * the handler asks the provider for the id only, never for the profile.
 */
final class OAuthLinkCallbackHandlerWithoutEmailTest extends UnitTestCase
{
    /**
     * @return iterable<string, array{string}>
     */
    public static function providers(): iterable
    {
        yield 'facebook' => ['facebook'];
        yield 'twitter' => ['twitter'];
        yield 'github' => ['github'];
        yield 'google' => ['google'];
    }

    #[DataProvider('providers')]
    public function testLinksAnAccountWithoutAnEmailByProviderId(string $name): void
    {
        $userId = $this->faker->uuid();
        $handler = $this->createHandler($userId, $name);
        $command = $this->createCommand($name);

        $handler->handle($userId, $this->createPayload($name, $userId), $command);

        $this->assertSame('linked', $command->getResponse()->getLinkResult());
    }

    private function createProvider(string $name): OAuthProviderInterface
    {
        $provider = $this->createMock(OAuthProviderInterface::class);
        $provider->method('getProvider')->willReturn(OAuthProvider::fromString($name));
        $provider->method('supportsPkce')->willReturn(true);
        $provider->method('exchangeCode')->willReturn('token');
        $provider->expects($this->once())->method('fetchProviderId')
            ->with('token')->willReturn('p-42');
        $provider->expects($this->never())->method('fetchProfile');

        return $provider;
    }

    private function createIdentities(
        string $userId,
        string $name,
    ): SocialIdentityRepositoryInterface
    {
        $identities = $this->createMock(SocialIdentityRepositoryInterface::class);
        $identities->method('findByProviderAndProviderId')->willReturn(null);
        $identities->method('findByUserIdAndProvider')->willReturn(null);
        $identities->expects($this->once())->method('save')->with(
            $this->callback(
                static fn (SocialIdentity $identity): bool => $identity->getUserId() === $userId
                    && $identity->getProviderId() === 'p-42'
                    && (string) $identity->getProvider() === $name
            )
        );

        return $identities;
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

    private function createUsers(string $userId): UserRepositoryInterface
    {
        $users = $this->createMock(UserRepositoryInterface::class);
        $users->method('findById')->willReturn(new User(
            $this->faker->safeEmail(),
            'ab',
            $this->faker->sha256(),
            (new UuidTransformer(new UuidFactory()))->transformFromString($userId),
        ));

        return $users;
    }

    private function createPublisher(string $userId, string $name): OAuthPublisherInterface
    {
        $publisher = $this->createMock(OAuthPublisherInterface::class);
        $publisher->expects($this->once())
            ->method('publishSocialIdentityLinked')
            ->with($userId, $name, 'session-id');

        return $publisher;
    }

    private function createHandler(string $userId, string $name): OAuthLinkCallbackHandler
    {
        $linker = new SocialIdentityLinker(
            $this->createIdentities($userId, $name),
            $this->createMock(IdFactoryInterface::class),
            $this->createMock(UnlinkedSocialIdentityRepositoryInterface::class),
            $this->createUsers($userId),
        );

        return new OAuthLinkCallbackHandler(
            new OAuthProviderRegistry(
                new OAuthProviderCollection($this->createProvider($name))
            ),
            $linker,
            $this->createPublisher($userId, $name),
            $this->createSessions($userId),
        );
    }

    private function createCommand(string $name): HandleOAuthCallbackCommand
    {
        return new HandleOAuthCallbackCommand(
            $name,
            'provider-code',
            'state',
            'binding',
            '127.0.0.1',
            'agent',
        );
    }

    private function createPayload(string $name, string $userId): OAuthStatePayload
    {
        return new OAuthStatePayload(
            $name,
            'verifier',
            hash('sha256', 'binding'),
            'https://api.example.test/callback',
            new DateTimeImmutable(),
            $userId,
            'session-id',
        );
    }
}
