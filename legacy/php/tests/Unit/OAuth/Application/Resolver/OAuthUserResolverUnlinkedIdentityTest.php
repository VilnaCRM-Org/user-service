<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\Resolver;

use App\OAuth\Application\Factory\OAuthUserFactory;
use App\OAuth\Application\Resolver\OAuthUserResolver;
use App\OAuth\Application\Service\SocialIdentityLinker;
use App\OAuth\Domain\Entity\UnlinkedSocialIdentity;
use App\OAuth\Domain\Exception\SocialIdentityUnlinkedException;
use App\OAuth\Domain\Repository\SocialIdentityRepositoryInterface;
use App\OAuth\Domain\Repository\UnlinkedSocialIdentityRepositoryInterface;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use App\OAuth\Domain\ValueObject\OAuthUserProfile;
use App\Shared\Infrastructure\Factory\UuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Factory\EventIdFactoryInterface;
use App\User\Application\Factory\IdFactoryInterface;
use App\User\Application\Query\FindUserByEmailQueryHandlerInterface;
use App\User\Domain\Contract\PasswordHasherInterface;
use App\User\Domain\Entity\User;
use App\User\Domain\Repository\UserRepositoryInterface;
use DateTimeImmutable;
use PHPUnit\Framework\MockObject\MockObject;

final class OAuthUserResolverUnlinkedIdentityTest extends UnitTestCase
{
    private SocialIdentityRepositoryInterface&MockObject $identities;
    private UnlinkedSocialIdentityRepositoryInterface&MockObject $unlinked;
    private UserRepositoryInterface&MockObject $users;
    private FindUserByEmailQueryHandlerInterface&MockObject $findByEmail;
    private OAuthUserResolver $resolver;
    private OAuthProvider $provider;
    private User $user;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->provider = OAuthProvider::fromString('github');
        $this->identities = $this->createMock(SocialIdentityRepositoryInterface::class);
        $this->unlinked = $this->createMock(
            UnlinkedSocialIdentityRepositoryInterface::class
        );
        $this->users = $this->createMock(UserRepositoryInterface::class);
        $this->findByEmail = $this->createMock(FindUserByEmailQueryHandlerInterface::class);
        $transformer = new UuidTransformer(new UuidFactory());
        $this->user = new User(
            $this->faker->safeEmail(),
            'ab',
            $this->faker->sha256(),
            $transformer->transformFromString($this->faker->uuid()),
        );
        $this->user->setConfirmed(true);
        $this->resolver = $this->createResolver($transformer);
    }

    public function testSignInDoesNotReattachAProviderTheUserUnlinked(): void
    {
        $profile = new OAuthUserProfile($this->user->getEmail(), 'Name', 'gh-42', true);
        $this->identities->method('findByProviderAndProviderId')->willReturn(null);
        $this->findByEmail->method('find')->willReturn($this->user);
        $this->unlinked->expects($this->once())
            ->method('findByUserAndProviderAccount')
            ->with($this->user->getId(), $this->provider, 'gh-42')
            ->willReturn(new UnlinkedSocialIdentity(
                $this->faker->uuid(),
                $this->provider,
                'gh-42',
                $this->user->getId(),
                new DateTimeImmutable(),
            ));
        $this->identities->expects($this->never())->method('save');
        $this->users->expects($this->never())->method('save');

        $this->expectException(SocialIdentityUnlinkedException::class);

        $this->resolver->resolve($this->provider, $profile);
    }

    public function testSignInStillAutoLinksAProviderTheUserNeverUnlinked(): void
    {
        $profile = new OAuthUserProfile($this->user->getEmail(), 'Name', 'gh-42', true);
        $this->identities->method('findByProviderAndProviderId')->willReturn(null);
        $this->findByEmail->method('find')->willReturn($this->user);
        $this->unlinked->method('findByUserAndProviderAccount')->willReturn(null);
        $this->identities->expects($this->once())->method('save');

        $result = $this->resolver->resolve($this->provider, $profile);

        $this->assertSame($this->user, $result->user);
        $this->assertFalse($result->newlyCreated);
    }

    private function createResolver(UuidTransformer $transformer): OAuthUserResolver
    {
        $idFactory = $this->createMock(IdFactoryInterface::class);
        $idFactory->method('create')->willReturn($this->faker->uuid());
        $eventIds = $this->createMock(EventIdFactoryInterface::class);
        $eventIds->method('generate')->willReturn($this->faker->uuid());
        $hasher = $this->createMock(PasswordHasherInterface::class);
        $hasher->method('hash')->willReturn($this->faker->sha256());

        return new OAuthUserResolver(
            $this->identities,
            $this->users,
            $this->findByEmail,
            new OAuthUserFactory($hasher, $eventIds, $transformer),
            new SocialIdentityLinker(
                $this->identities,
                $idFactory,
                $this->unlinked,
                $this->users,
            ),
        );
    }
}
