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
use PHPUnit\Framework\Attributes\DataProvider;

/**
 * Facebook and X never vouch for the e-mail of the account. The explicit link
 * flow is already bound to the signed-in user, so it must still succeed.
 */
final class OAuthLinkCallbackHandlerUnverifiedEmailTest extends UnitTestCase
{
    /**
     * @return iterable<string, array{string}>
     */
    public static function unverifiedEmailProviders(): iterable
    {
        yield 'facebook' => ['facebook'];
        yield 'twitter' => ['twitter'];
    }

    #[DataProvider('unverifiedEmailProviders')]
    public function testLinksAProviderThatDoesNotVouchForTheEmail(string $name): void
    {
        $userId = $this->faker->uuid();
        $oAuthProvider = $this->createMock(OAuthProviderInterface::class);
        $oAuthProvider->method('getProvider')
            ->willReturn(OAuthProvider::fromString($name));
        $oAuthProvider->method('supportsPkce')->willReturn(true);
        $oAuthProvider->method('exchangeCode')->willReturn('token');
        $oAuthProvider->method('fetchProfile')->willReturn(
            new OAuthUserProfile($this->faker->safeEmail(), 'Name', 'p-42', false)
        );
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
        $publisher = $this->createMock(OAuthPublisherInterface::class);
        $publisher->expects($this->once())
            ->method('publishSocialIdentityLinked')
            ->with($userId, $name, 'session-id');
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
        $users = $this->createMock(UserRepositoryInterface::class);
        $users->method('findById')->willReturn(new User(
            $this->faker->safeEmail(),
            'ab',
            $this->faker->sha256(),
            (new UuidTransformer(new UuidFactory()))->transformFromString($userId),
        ));
        $handler = new OAuthLinkCallbackHandler(
            new OAuthProviderRegistry(new OAuthProviderCollection($oAuthProvider)),
            new SocialIdentityLinker(
                $identities,
                $this->createMock(IdFactoryInterface::class),
                $this->createMock(UnlinkedSocialIdentityRepositoryInterface::class),
                $users,
            ),
            $publisher,
            $sessions,
        );
        $command = new HandleOAuthCallbackCommand(
            $name,
            'provider-code',
            'state',
            'binding',
            '127.0.0.1',
            'agent',
        );
        $payload = new OAuthStatePayload(
            $name,
            'verifier',
            hash('sha256', 'binding'),
            'https://api.example.test/callback',
            new DateTimeImmutable(),
            $userId,
            'session-id',
        );

        $handler->handle($userId, $payload, $command);

        $this->assertSame('linked', $command->getResponse()->getLinkResult());
    }
}
